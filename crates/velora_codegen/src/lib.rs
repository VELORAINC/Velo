use std::collections::HashMap;
use std::fmt::Write as _;
use thiserror::Error;
use velora_ast::*;

#[derive(Debug, Error)]
pub enum CodegenError {
    #[error("{0}")]
    Message(String),
}

pub struct Codegen {
    tmp: usize,
    str_consts: Vec<(String, String)>, // name, value
    str_count: usize,
    loop_count: usize,
    if_count: usize,
    scopes: Vec<HashMap<String, VarInfo>>,
    functions: HashMap<String, Function>,
}

#[derive(Clone)]
struct VarInfo {
    ptr: String,
    ty: Type,
}

impl Codegen {
    pub fn new() -> Self {
        Self {
            tmp: 0,
            str_consts: Vec::new(),
            str_count: 0,
            loop_count: 0,
            if_count: 0,
            scopes: Vec::new(),
            functions: HashMap::new(),
        }
    }

    pub fn generate(mut self, program: &Program) -> Result<String, CodegenError> {
        for f in &program.functions {
            self.functions.insert(f.name.clone(), f.clone());
        }

        let mut body = String::new();
        for f in &program.functions {
            self.emit_function(f, &mut body)?;
        }

        // preamble
        let mut pre = String::new();
        writeln!(pre, "; Velora v0.1 generated LLVM IR").unwrap();
        writeln!(pre, "target triple = \"x86_64-pc-linux-gnu\"").unwrap();
        writeln!(pre).unwrap();
        writeln!(pre, "%velora_string = type {{ i8*, i64 }}").unwrap();
        writeln!(pre).unwrap();
        writeln!(pre, "declare void @velora_show_int(i64)").unwrap();
        writeln!(pre, "declare void @velora_show_bool(i1)").unwrap();
        writeln!(pre, "declare void @velora_show_string(%velora_string)").unwrap();
        writeln!(pre, "declare i1 @velora_string_eq(%velora_string, %velora_string)").unwrap();
        writeln!(pre, "declare void @velora_panic_div_zero()").unwrap();
        writeln!(pre).unwrap();

        // string constants
        for (name, value) in &self.str_consts {
            let bytes = value.as_bytes();
            let mut esc = String::new();
            for b in bytes {
                if *b >= 32 && *b < 127 && *b != b'"' && *b != b'\\' {
                    esc.push(*b as char);
                } else {
                    write!(esc, "\\{:02X}", b).unwrap();
                }
            }
            write!(esc, "\\00").unwrap();
            writeln!(pre, "@{} = private unnamed_addr constant [{} x i8] c\"{}\"", name, bytes.len() + 1, esc).unwrap();
        }
        if !self.str_consts.is_empty() { writeln!(pre).unwrap(); }

        pre.push_str(&body);
        Ok(pre)
    }

    fn emit_function(&mut self, f: &Function, out: &mut String) -> Result<(), CodegenError> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.tmp = 0;

        let is_main = f.name == "main";
        let llvm_ret = llvm_type(f.return_type);
        let params: Vec<String> = f.params.iter().map(|p| format!("{} %{}", llvm_type(p.ty), p.name)).collect();

        let fn_name = if is_main { "main" } else { &f.name };
        // For Velora main returning Void, we emit i32 @main
        let sig_ret = if is_main && f.return_type == Type::Void { "i32" } else { llvm_ret };
        writeln!(out, "define {} @{}({}) {{", sig_ret, fn_name, params.join(", ")).unwrap();
        writeln!(out, "entry:").unwrap();

        // allocate params
        for p in &f.params {
            let ptr = self.fresh("%p");
            writeln!(out, "  {} = alloca {}", ptr, llvm_type(p.ty)).unwrap();
            writeln!(out, "  store {} %{}, {}* {}", llvm_type(p.ty), p.name, llvm_type(p.ty), ptr).unwrap();
            self.declare(p.name.clone(), VarInfo { ptr, ty: p.ty });
        }

        let mut terminated = self.emit_block(&f.body, out, f.return_type, is_main)?;
        if !terminated {
            if is_main && f.return_type == Type::Void {
                writeln!(out, "  ret i32 0").unwrap();
            } else if f.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                // should be caught by sema; emit undef-like default
                writeln!(out, "  ret {} {}", llvm_type(f.return_type), default_value(f.return_type)).unwrap();
            }
            terminated = true;
        }
        let _ = terminated;
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_block(&mut self, block: &Block, out: &mut String, ret_ty: Type, is_main: bool) -> Result<bool, CodegenError> {
        self.scopes.push(HashMap::new());
        let mut terminated = false;
        for s in &block.statements {
            if terminated { break; }
            terminated = self.emit_stmt(s, out, ret_ty, is_main)?;
        }
        self.scopes.pop();
        Ok(terminated)
    }

    fn emit_stmt(&mut self, stmt: &Stmt, out: &mut String, ret_ty: Type, is_main: bool) -> Result<bool, CodegenError> {
        match stmt {
            Stmt::VarDecl { name, ty, init, .. } | Stmt::ConstDecl { name, ty, init, .. } => {
                let val = self.emit_expr(init, out)?;
                let ptr = self.fresh("%p");
                writeln!(out, "  {} = alloca {}", ptr, llvm_type(*ty)).unwrap();
                writeln!(out, "  store {} {}, {}* {}", llvm_type(*ty), val, llvm_type(*ty), ptr).unwrap();
                self.declare(name.clone(), VarInfo { ptr, ty: *ty });
                Ok(false)
            }
            Stmt::Assign { name, value, .. } => {
                let val = self.emit_expr(value, out)?;
                let var = self.lookup(name).ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let ty = var.ty;
                let ptr = var.ptr.clone();
                writeln!(out, "  store {} {}, {}* {}", llvm_type(ty), val, llvm_type(ty), ptr).unwrap();
                Ok(false)
            }
            Stmt::If { cond, then_block, else_block, .. } => {
                let cond_val = self.emit_expr(cond, out)?;
                let id = self.if_count; self.if_count += 1;
                let then_l = format!("then{id}");
                let else_l = format!("else{id}");
                let end_l = format!("ifend{id}");
                let has_else = else_block.is_some();
                let else_target = if has_else { &else_l } else { &end_l };
                writeln!(out, "  br i1 {}, label %{}, label %{}", cond_val, then_l, else_target).unwrap();

                writeln!(out, "{}:", then_l).unwrap();
                let then_term = self.emit_block(then_block, out, ret_ty, is_main)?;
                if !then_term { writeln!(out, "  br label %{}", end_l).unwrap(); }

                let else_term = if let Some(eb) = else_block {
                    writeln!(out, "{}:", else_l).unwrap();
                    let t = self.emit_block(eb, out, ret_ty, is_main)?;
                    if !t { writeln!(out, "  br label %{}", end_l).unwrap(); }
                    t
                } else { false };

                if !(then_term && else_term) {
                    writeln!(out, "{}:", end_l).unwrap();
                    Ok(false)
                } else {
                    Ok(true)
                }
            }
            Stmt::While { cond, body, .. } => {
                let id = self.loop_count; self.loop_count += 1;
                let cond_l = format!("loopcond{id}");
                let body_l = format!("loopbody{id}");
                let end_l = format!("loopend{id}");
                writeln!(out, "  br label %{}", cond_l).unwrap();
                writeln!(out, "{}:", cond_l).unwrap();
                let cond_val = self.emit_expr(cond, out)?;
                writeln!(out, "  br i1 {}, label %{}, label %{}", cond_val, body_l, end_l).unwrap();
                writeln!(out, "{}:", body_l).unwrap();
                let body_term = self.emit_block(body, out, ret_ty, is_main)?;
                if !body_term { writeln!(out, "  br label %{}", cond_l).unwrap(); }
                writeln!(out, "{}:", end_l).unwrap();
                Ok(false)
            }
            Stmt::Show { value, .. } => {
                let ty = expr_type(value, &self.scopes, &self.functions);
                let val = self.emit_expr(value, out)?;
                match ty {
                    Type::Int => { writeln!(out, "  call void @velora_show_int(i64 {})", val).unwrap(); }
                    Type::Bool => { writeln!(out, "  call void @velora_show_bool(i1 {})", val).unwrap(); }
                    Type::String => { writeln!(out, "  call void @velora_show_string(%velora_string {})", val).unwrap(); }
                    _ => {}
                }
                Ok(false)
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    let val = self.emit_expr(v, out)?;
                    if is_main && ret_ty == Type::Int {
                        let trunc = self.fresh("%r");
                        writeln!(out, "  {} = trunc i64 {} to i32", trunc, val).unwrap();
                        writeln!(out, "  ret i32 {}", trunc).unwrap();
                    } else {
                        writeln!(out, "  ret {} {}", llvm_type(ret_ty), val).unwrap();
                    }
                } else if is_main {
                    writeln!(out, "  ret i32 0").unwrap();
                } else {
                    writeln!(out, "  ret void").unwrap();
                }
                Ok(true)
            }
            Stmt::Expr(e) => {
                self.emit_expr(e, out)?;
                Ok(false)
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr, out: &mut String) -> Result<String, CodegenError> {
        match expr {
            Expr::Int(v, _) => Ok(v.to_string()),
            Expr::Bool(v, _) => Ok(if *v { "1".into() } else { "0".into() }),
            Expr::String(s, _) => {
                let name = format!(".str{}", self.str_count);
                self.str_count += 1;
                self.str_consts.push((name.clone(), s.clone()));
                let len = s.as_bytes().len() + 1;
                let ptr = self.fresh("%s");
                writeln!(out, "  {} = getelementptr inbounds [{} x i8], [{} x i8]* @{}, i64 0, i64 0", ptr, len, len, name).unwrap();
                let s1 = self.fresh("%sv");
                writeln!(out, "  {} = insertvalue %velora_string undef, i8* {}, 0", s1, ptr).unwrap();
                let s2 = self.fresh("%sv");
                writeln!(out, "  {} = insertvalue %velora_string {}, i64 {}, 1", s2, s1, s.as_bytes().len()).unwrap();
                Ok(s2)
            }
            Expr::Ident(name, _) => {
                let var = self.lookup(name).ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let ty = var.ty;
                let ptr = var.ptr.clone();
                let dst = self.fresh("%v");
                writeln!(out, "  {} = load {}, {}* {}", dst, llvm_type(ty), llvm_type(ty), ptr).unwrap();
                Ok(dst)
            }
            Expr::Group(inner, _) => self.emit_expr(inner, out),
            Expr::Unary { op, expr, .. } => {
                let val = self.emit_expr(expr, out)?;
                let dst = self.fresh("%u");
                match op {
                    UnaryOp::Not => { writeln!(out, "  {} = xor i1 {}, 1", dst, val).unwrap(); }
                    UnaryOp::Neg => { writeln!(out, "  {} = sub i64 0, {}", dst, val).unwrap(); }
                }
                Ok(dst)
            }
            Expr::Binary { op, left, right, .. } => {
                let lt = expr_type(left, &self.scopes, &self.functions);
                let l = self.emit_expr(left, out)?;
                let r = self.emit_expr(right, out)?;
                let dst = self.fresh("%b");
                match op {
                    BinaryOp::Add => { writeln!(out, "  {} = add i64 {}, {}", dst, l, r).unwrap(); }
                    BinaryOp::Sub => { writeln!(out, "  {} = sub i64 {}, {}", dst, l, r).unwrap(); }
                    BinaryOp::Mul => { writeln!(out, "  {} = mul i64 {}, {}", dst, l, r).unwrap(); }
                    BinaryOp::Div => {
                        let ok_l = format!("divok{}", self.loop_count); self.loop_count += 1;
                        let bad_l = format!("divzero{}", self.loop_count); self.loop_count += 1;
                        let iszero = self.fresh("%dz");
                        writeln!(out, "  {} = icmp eq i64 {}, 0", iszero, r).unwrap();
                        writeln!(out, "  br i1 {}, label %{}, label %{}", iszero, bad_l, ok_l).unwrap();
                        writeln!(out, "{}:", bad_l).unwrap();
                        writeln!(out, "  call void @velora_panic_div_zero()").unwrap();
                        writeln!(out, "  unreachable").unwrap();
                        writeln!(out, "{}:", ok_l).unwrap();
                        writeln!(out, "  {} = sdiv i64 {}, {}", dst, l, r).unwrap();
                    }
                    BinaryOp::Mod => {
                        let ok_l = format!("modok{}", self.loop_count); self.loop_count += 1;
                        let bad_l = format!("modzero{}", self.loop_count); self.loop_count += 1;
                        let iszero = self.fresh("%mz");
                        writeln!(out, "  {} = icmp eq i64 {}, 0", iszero, r).unwrap();
                        writeln!(out, "  br i1 {}, label %{}, label %{}", iszero, bad_l, ok_l).unwrap();
                        writeln!(out, "{}:", bad_l).unwrap();
                        writeln!(out, "  call void @velora_panic_div_zero()").unwrap();
                        writeln!(out, "  unreachable").unwrap();
                        writeln!(out, "{}:", ok_l).unwrap();
                        writeln!(out, "  {} = srem i64 {}, {}", dst, l, r).unwrap();
                    }
                    BinaryOp::Eq | BinaryOp::Neq | BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                        if lt == Type::String {
                            let eq = self.fresh("%seq");
                            writeln!(out, "  {} = call i1 @velora_string_eq(%velora_string {}, %velora_string {})", eq, l, r).unwrap();
                            if matches!(op, BinaryOp::Neq) {
                                writeln!(out, "  {} = xor i1 {}, 1", dst, eq).unwrap();
                            } else {
                                return Ok(eq);
                            }
                        } else {
                            let pred = match (op, lt) {
                                (BinaryOp::Eq, _) => "eq",
                                (BinaryOp::Neq, _) => "ne",
                                (BinaryOp::Lt, _) => "slt",
                                (BinaryOp::Lte, _) => "sle",
                                (BinaryOp::Gt, _) => "sgt",
                                (BinaryOp::Gte, _) => "sge",
                                _ => "eq",
                            };
                            let ity = if lt == Type::Bool { "i1" } else { "i64" };
                            writeln!(out, "  {} = icmp {} {} {}, {}", dst, pred, ity, l, r).unwrap();
                        }
                    }
                }
                Ok(dst)
            }
            Expr::Call { callee, args, .. } => {
                let mut vals = Vec::new();
                for a in args { vals.push(self.emit_expr(a, out)?); }
                let sig = self.functions.get(callee).cloned();
                if let Some(f) = sig {
                    let ret = f.return_type;
                    let arg_strs: Vec<String> = vals.iter().zip(f.params.iter()).map(|(v, p)| format!("{} {}", llvm_type(p.ty), v)).collect();
                    if ret == Type::Void {
                        writeln!(out, "  call void @{}({})", callee, arg_strs.join(", ")).unwrap();
                        Ok("0".into()) // shouldn't be used
                    } else {
                        let dst = self.fresh("%c");
                        writeln!(out, "  {} = call {} @{}({})", dst, llvm_type(ret), callee, arg_strs.join(", ")).unwrap();
                        Ok(dst)
                    }
                } else {
                    Err(CodegenError::Message(format!("unknown function {callee}")))
                }
            }
        }
    }

    fn fresh(&mut self, prefix: &str) -> String {
        let n = self.tmp; self.tmp += 1;
        format!("{}{}", prefix, n)
    }

    fn declare(&mut self, name: String, var: VarInfo) {
        self.scopes.last_mut().unwrap().insert(name, var);
    }

    fn lookup(&self, name: &str) -> Option<VarInfo> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) { return Some(v.clone()); }
        }
        None
    }
}

impl Default for Codegen { fn default() -> Self { Self::new() } }

fn llvm_type(t: Type) -> &'static str {
    match t {
        Type::Int => "i64",
        Type::Bool => "i1",
        Type::String => "%velora_string",
        Type::Void => "void",
    }
}

fn default_value(t: Type) -> &'static str {
    match t {
        Type::Int => "0",
        Type::Bool => "0",
        Type::String => "undef",
        Type::Void => "",
    }
}

fn expr_type(expr: &Expr, scopes: &[HashMap<String, VarInfo>], functions: &HashMap<String, Function>) -> Type {
    match expr {
        Expr::Int(_, _) => Type::Int,
        Expr::Bool(_, _) => Type::Bool,
        Expr::String(_, _) => Type::String,
        Expr::Ident(name, _) => {
            for s in scopes.iter().rev() {
                if let Some(v) = s.get(name) { return v.ty; }
            }
            Type::Void
        }
        Expr::Group(inner, _) => expr_type(inner, scopes, functions),
        Expr::Unary { op, .. } => match op { UnaryOp::Not => Type::Bool, UnaryOp::Neg => Type::Int },
        Expr::Binary { op, .. } => match op {
            BinaryOp::Add|BinaryOp::Sub|BinaryOp::Mul|BinaryOp::Div|BinaryOp::Mod => Type::Int,
            _ => Type::Bool,
        },
        Expr::Call { callee, .. } => functions.get(callee).map(|f| f.return_type).unwrap_or(Type::Void),
    }
}

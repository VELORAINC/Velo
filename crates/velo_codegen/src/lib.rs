use std::collections::HashMap;
use std::fmt::Write as _;
use thiserror::Error;
use velo_ast::*;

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
    functions: HashMap<String, TypedFunction>,
    loop_stack: Vec<(String, String)>,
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
            loop_stack: Vec::new(),
        }
    }

    pub fn generate(mut self, program: &TypedProgram) -> Result<String, CodegenError> {
        for f in &program.functions {
            self.functions.insert(f.name.clone(), f.clone());
        }

        let mut body = String::new();
        for f in &program.functions {
            self.emit_function(f, &mut body)?;
        }

        let mut pre = String::new();
        writeln!(pre, "; Velo v0.1 generated LLVM IR").unwrap();
        writeln!(pre, "target triple = \"x86_64-pc-linux-gnu\"").unwrap();
        writeln!(pre).unwrap();
        writeln!(pre, "%velo_string = type {{ i8*, i64 }}").unwrap();
        writeln!(pre).unwrap();
        writeln!(pre, "declare void @velo_show_int(i64)").unwrap();
        writeln!(pre, "declare void @velo_show_double(double)").unwrap();
        writeln!(pre, "declare void @velo_show_float(float)").unwrap();
        writeln!(pre, "declare void @velo_show_bool(i1)").unwrap();
        writeln!(pre, "declare void @velo_show_string(%velo_string)").unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_int(i1, i64)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_double(i1, double)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_float(i1, float)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_bool(i1, i1)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_string(i1, %velo_string)"
        )
        .unwrap();
        writeln!(pre, "declare i1 @velo_string_eq(%velo_string, %velo_string)").unwrap();
        writeln!(pre, "declare void @velo_panic_div_zero()").unwrap();
        writeln!(pre, "declare void @velo_panic_nil_unwrap()").unwrap();
        writeln!(pre).unwrap();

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
            writeln!(
                pre,
                "@{} = private unnamed_addr constant [{} x i8] c\"{}\"",
                name,
                bytes.len() + 1,
                esc
            )
            .unwrap();
        }
        if !self.str_consts.is_empty() {
            writeln!(pre).unwrap();
        }

        pre.push_str(&body);
        Ok(pre)
    }

    fn emit_function(
        &mut self,
        f: &TypedFunction,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.tmp = 0;

        let is_main = f.name == "main";
        let llvm_ret = llvm_type(&f.return_type);
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| format!("{} %{}", llvm_type(&p.ty), p.name))
            .collect();

        let fn_name = if is_main { "main" } else { &f.name };
        let sig_ret = if is_main && f.return_type == Type::Int {
            "i32".to_string()
        } else if is_main && f.return_type == Type::Void {
            "i32".to_string()
        } else {
            llvm_ret.clone()
        };
        writeln!(out, "define {} @{}({}) {{", sig_ret, fn_name, params.join(", ")).unwrap();
        writeln!(out, "entry:").unwrap();

        for p in &f.params {
            let ptr = self.fresh("%p");
            writeln!(out, "  {} = alloca {}", ptr, llvm_type(&p.ty)).unwrap();
            writeln!(
                out,
                "  store {} %{}, {}* {}",
                llvm_type(&p.ty),
                p.name,
                llvm_type(&p.ty),
                ptr
            )
            .unwrap();
            self.declare(p.name.clone(), VarInfo { ptr, ty: p.ty.clone() });
        }

        let terminated = self.emit_block(&f.body, out, &f.return_type, is_main)?;
        if !terminated {
            if is_main {
                writeln!(out, "  ret i32 0").unwrap();
            } else if f.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&f.return_type),
                    default_value(&f.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_block(
        &mut self,
        block: &TypedBlock,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        self.scopes.push(HashMap::new());
        let result = self.emit_block_stmts(block, out, ret_ty, is_main);
        self.scopes.pop();
        result
    }

    fn emit_block_stmts(
        &mut self,
        block: &TypedBlock,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        let mut terminated = false;
        for s in &block.statements {
            if terminated {
                break;
            }
            terminated = self.emit_stmt(s, out, ret_ty, is_main)?;
        }
        Ok(terminated)
    }

    fn emit_stmt(
        &mut self,
        stmt: &TypedStmt,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        match stmt {
            TypedStmt::VarDecl {
                name, ty, init, ..
            } => {
                let val = self.emit_expr(init, out)?;
                let lty = llvm_type(ty);
                let ptr = self.fresh("%p");
                writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
                writeln!(out, "  store {} {}, {}* {}", lty, val, lty, ptr).unwrap();
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr,
                        ty: ty.clone(),
                    },
                );
                Ok(false)
            }
            TypedStmt::Assign { name, value, .. } => {
                let val = self.emit_expr(value, out)?;
                let var = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let lty = llvm_type(&var.ty);
                writeln!(out, "  store {} {}, {}* {}", lty, val, lty, var.ptr).unwrap();
                Ok(false)
            }
            TypedStmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let cond_val = self.emit_expr(cond, out)?;
                let id = self.if_count;
                self.if_count += 1;
                let then_l = format!("then{id}");
                let else_l = format!("else{id}");
                let end_l = format!("ifend{id}");
                let else_target = if else_block.is_some() {
                    &else_l
                } else {
                    &end_l
                };
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    cond_val, then_l, else_target
                )
                .unwrap();

                writeln!(out, "{}:", then_l).unwrap();
                let then_term = self.emit_block(then_block, out, ret_ty, is_main)?;
                if !then_term {
                    writeln!(out, "  br label %{}", end_l).unwrap();
                }

                let else_term = if let Some(eb) = else_block {
                    writeln!(out, "{}:", else_l).unwrap();
                    let t = self.emit_block(eb, out, ret_ty, is_main)?;
                    if !t {
                        writeln!(out, "  br label %{}", end_l).unwrap();
                    }
                    t
                } else {
                    false
                };

                if !(then_term && else_term) {
                    writeln!(out, "{}:", end_l).unwrap();
                    Ok(false)
                } else {
                    Ok(true)
                }
            }
            TypedStmt::IfLet {
                name,
                ty,
                value,
                then_block,
                else_block,
                ..
            } => {
                let opt = self.emit_expr(value, out)?;
                let opt_ty = llvm_type(&value.ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();

                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("some{id}");
                let none_l = format!("none{id}");
                let end_l = format!("ifletend{id}");
                let none_target = if else_block.is_some() {
                    &none_l
                } else {
                    &end_l
                };
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    has, some_l, none_target
                )
                .unwrap();

                writeln!(out, "{}:", some_l).unwrap();
                let payload = self.fresh("%some");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, opt_ty, opt).unwrap();
                let lty = llvm_type(ty);
                let ptr = self.fresh("%p");
                writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
                writeln!(out, "  store {} {}, {}* {}", lty, payload, lty, ptr).unwrap();

                self.scopes.push(HashMap::new());
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr,
                        ty: ty.clone(),
                    },
                );
                let then_term = self.emit_block_stmts(then_block, out, ret_ty, is_main)?;
                self.scopes.pop();
                if !then_term {
                    writeln!(out, "  br label %{}", end_l).unwrap();
                }

                let else_term = if let Some(eb) = else_block {
                    writeln!(out, "{}:", none_l).unwrap();
                    let t = self.emit_block(eb, out, ret_ty, is_main)?;
                    if !t {
                        writeln!(out, "  br label %{}", end_l).unwrap();
                    }
                    t
                } else {
                    false
                };

                if !(then_term && else_term) {
                    writeln!(out, "{}:", end_l).unwrap();
                    Ok(false)
                } else {
                    Ok(true)
                }
            }
            TypedStmt::While { cond, body, .. } => {
                let id = self.loop_count;
                self.loop_count += 1;
                let cond_l = format!("loopcond{id}");
                let body_l = format!("loopbody{id}");
                let end_l = format!("loopend{id}");
                writeln!(out, "  br label %{}", cond_l).unwrap();
                writeln!(out, "{}:", cond_l).unwrap();
                let cond_val = self.emit_expr(cond, out)?;
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    cond_val, body_l, end_l
                )
                .unwrap();
                writeln!(out, "{}:", body_l).unwrap();
                self.loop_stack
                    .push((end_l.clone(), cond_l.clone()));
                let body_term = self.emit_block(body, out, ret_ty, is_main);
                self.loop_stack.pop();
                let body_term = body_term?;
                if !body_term {
                    writeln!(out, "  br label %{}", cond_l).unwrap();
                }
                writeln!(out, "{}:", end_l).unwrap();
                Ok(false)
            }
            TypedStmt::ForIn {
                name,
                ty,
                iterable,
                body,
                ..
            } => {
                let range = self.emit_expr(iterable, out)?;
                let range_ty = llvm_type(&iterable.ty);
                let start = self.fresh("%range_start");
                writeln!(out, "  {} = extractvalue {} {}, 0", start, range_ty, range)
                    .unwrap();
                let end = self.fresh("%range_end");
                writeln!(out, "  {} = extractvalue {} {}, 1", end, range_ty, range)
                    .unwrap();

                let id = self.loop_count;
                self.loop_count += 1;
                let cond_l = format!("forcond{id}");
                let body_l = format!("forbody{id}");
                let inc_l = format!("forinc{id}");
                let end_l = format!("forend{id}");

                let lty = llvm_type(ty);
                let ptr = self.fresh("%forvar");
                writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
                writeln!(out, "  store {} {}, {}* {}", lty, start, lty, ptr).unwrap();

                self.scopes.push(HashMap::new());
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr: ptr.clone(),
                        ty: ty.clone(),
                    },
                );

                writeln!(out, "  br label %{}", cond_l).unwrap();
                writeln!(out, "{}:", cond_l).unwrap();
                let current = self.fresh("%forcur");
                writeln!(out, "  {} = load {}, {}* {}", current, lty, lty, ptr).unwrap();
                let in_range = self.fresh("%forin");
                writeln!(
                    out,
                    "  {} = icmp slt {} {}, {}",
                    in_range, lty, current, end
                )
                .unwrap();
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    in_range, body_l, end_l
                )
                .unwrap();

                writeln!(out, "{}:", body_l).unwrap();
                self.loop_stack
                    .push((end_l.clone(), inc_l.clone()));
                let body_term = self.emit_block(body, out, ret_ty, is_main);
                self.loop_stack.pop();
                let body_term = body_term?;
                if !body_term {
                    writeln!(out, "  br label %{}", inc_l).unwrap();
                }

                writeln!(out, "{}:", inc_l).unwrap();
                let next = self.fresh("%fornext");
                writeln!(out, "  {} = add {} {}, 1", next, lty, current).unwrap();
                writeln!(out, "  store {} {}, {}* {}", lty, next, lty, ptr).unwrap();
                writeln!(out, "  br label %{}", cond_l).unwrap();

                writeln!(out, "{}:", end_l).unwrap();
                self.scopes.pop();
                Ok(false)
            }
            TypedStmt::Break(_) => {
                let target = self
                    .loop_stack
                    .last()
                    .map(|(end, _)| end.clone())
                    .ok_or_else(|| CodegenError::Message("'break' outside of a loop".into()))?;
                writeln!(out, "  br label %{}", target).unwrap();
                Ok(true)
            }
            TypedStmt::Continue(_) => {
                let target = self
                    .loop_stack
                    .last()
                    .map(|(_, cont)| cont.clone())
                    .ok_or_else(|| CodegenError::Message("'continue' outside of a loop".into()))?;
                writeln!(out, "  br label %{}", target).unwrap();
                Ok(true)
            }
            TypedStmt::Show { value, .. } => {
                let val = self.emit_expr(value, out)?;
                self.emit_show(&value.ty, &val, out)?;
                Ok(false)
            }
            TypedStmt::Return { value, .. } => {
                if let Some(v) = value {
                    let val = self.emit_expr(v, out)?;
                    if is_main && ret_ty == &Type::Int {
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
            TypedStmt::Expr(e) => {
                self.emit_expr(e, out)?;
                Ok(false)
            }
        }
    }

    fn emit_show(&mut self, ty: &Type, val: &str, out: &mut String) -> Result<(), CodegenError> {
        match ty {
            Type::Int => {
                writeln!(out, "  call void @velo_show_int(i64 {})", val).unwrap();
            }
            Type::Double => {
                writeln!(out, "  call void @velo_show_double(double {})", val).unwrap();
            }
            Type::Float => {
                writeln!(out, "  call void @velo_show_float(float {})", val).unwrap();
            }
            Type::Bool => {
                writeln!(out, "  call void @velo_show_bool(i1 {})", val).unwrap();
            }
            Type::String => {
                writeln!(out, "  call void @velo_show_string(%velo_string {})", val).unwrap();
            }
            Type::Optional(_) => {
                let lty = llvm_type(ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, lty, val).unwrap();
                let payload = self.fresh("%val");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, lty, val).unwrap();
                let inner = ty.unwrapped().unwrap();
                let fn_name = match inner {
                    Type::Int => "velo_show_optional_int",
                    Type::Double => "velo_show_optional_double",
                    Type::Float => "velo_show_optional_float",
                    Type::Bool => "velo_show_optional_bool",
                    Type::String => "velo_show_optional_string",
                    _ => {
                        return Err(CodegenError::Message(format!(
                            "show() does not support type '{}'",
                            ty
                        )));
                    }
                };
                writeln!(
                    out,
                    "  call void @{}(i1 {}, {} {})",
                    fn_name,
                    has,
                    llvm_type(inner),
                    payload
                )
                .unwrap();
            }
            _ => {
                return Err(CodegenError::Message(format!(
                    "show() does not support type '{}'",
                    ty
                )));
            }
        }
        Ok(())
    }

    fn emit_expr(&mut self, expr: &TypedExpr, out: &mut String) -> Result<String, CodegenError> {
        match &expr.kind {
            TypedExprKind::Int(v) => Ok(v.to_string()),
            TypedExprKind::Float(v) => Ok(format_float_const(*v)),
            TypedExprKind::Bool(v) => Ok(if *v { "1".into() } else { "0".into() }),
            TypedExprKind::String(s) => self.emit_string_const(s, out),
            TypedExprKind::Nil => Ok("zeroinitializer".into()),
            TypedExprKind::Ident(name) => {
                let var = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let lty = llvm_type(&var.ty);
                let dst = self.fresh("%v");
                writeln!(out, "  {} = load {}, {}* {}", dst, lty, lty, var.ptr).unwrap();
                Ok(dst)
            }
            TypedExprKind::Group(inner) => self.emit_expr(inner, out),
            TypedExprKind::Unary { op, expr: inner } => {
                let val = self.emit_expr(inner, out)?;
                let dst = self.fresh("%u");
                match op {
                    UnaryOp::Not => {
                        writeln!(out, "  {} = xor i1 {}, 1", dst, val).unwrap();
                    }
                    UnaryOp::Neg => match &inner.ty {
                        Type::Int => {
                            writeln!(out, "  {} = sub i64 0, {}", dst, val).unwrap();
                        }
                        Type::Double => {
                            writeln!(out, "  {} = fneg double {}", dst, val).unwrap();
                        }
                        Type::Float => {
                            writeln!(out, "  {} = fneg float {}", dst, val).unwrap();
                        }
                        other => {
                            return Err(CodegenError::Message(format!(
                                "cannot negate type '{}'",
                                other
                            )));
                        }
                    },
                }
                Ok(dst)
            }
            TypedExprKind::Binary { op, left, right } => {
                self.emit_binary(*op, left, right, &expr.ty, out)
            }
            TypedExprKind::Call { callee, args } => {
                let mut vals = Vec::new();
                for a in args {
                    vals.push(self.emit_expr(a, out)?);
                }
                let f = self.functions.get(callee).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown function {callee}"))
                })?;
                let arg_strs: Vec<String> = vals
                    .iter()
                    .zip(f.params.iter())
                    .map(|(v, p)| format!("{} {}", llvm_type(&p.ty), v))
                    .collect();
                if f.return_type == Type::Void {
                    writeln!(out, "  call void @{}({})", callee, arg_strs.join(", ")).unwrap();
                    Ok("0".into())
                } else {
                    let dst = self.fresh("%c");
                    writeln!(
                        out,
                        "  {} = call {} @{}({})",
                        dst,
                        llvm_type(&f.return_type),
                        callee,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    Ok(dst)
                }
            }
            TypedExprKind::ForceUnwrap(inner) => {
                let opt = self.emit_expr(inner, out)?;
                let opt_ty = llvm_type(&inner.ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();
                let ok_l = format!("unwrapok{}", self.loop_count);
                self.loop_count += 1;
                let bad_l = format!("unwrapnil{}", self.loop_count);
                self.loop_count += 1;
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    has, ok_l, bad_l
                )
                .unwrap();
                writeln!(out, "{}:", bad_l).unwrap();
                writeln!(out, "  call void @velo_panic_nil_unwrap()").unwrap();
                writeln!(out, "  unreachable").unwrap();
                writeln!(out, "{}:", ok_l).unwrap();
                let dst = self.fresh("%unwrapped");
                writeln!(out, "  {} = extractvalue {} {}, 1", dst, opt_ty, opt).unwrap();
                Ok(dst)
            }
            TypedExprKind::InjectOptional(inner) => {
                let payload = self.emit_expr(inner, out)?;
                let opt_ty = llvm_type(&expr.ty);
                let with_payload = self.fresh("%opt");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, {} {}, 1",
                    with_payload,
                    opt_ty,
                    llvm_type(&inner.ty),
                    payload
                )
                .unwrap();
                let dst = self.fresh("%opt");
                writeln!(
                    out,
                    "  {} = insertvalue {} {}, i1 1, 0",
                    dst, opt_ty, with_payload
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::NilCoalesce { left, right } => {
                self.emit_nil_coalesce(left, right, &expr.ty, out)
            }
            TypedExprKind::Range {
                start,
                end,
                inclusive,
            } => {
                let start_val = self.emit_expr(start, out)?;
                let mut end_val = self.emit_expr(end, out)?;
                if *inclusive {
                    let next = self.fresh("%range_next");
                    writeln!(out, "  {} = add i64 {}, 1", next, end_val).unwrap();
                    end_val = next;
                }
                let range_ty = llvm_type(&expr.ty);
                let with_start = self.fresh("%range");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, i64 {}, 0",
                    with_start, range_ty, start_val
                )
                .unwrap();
                let dst = self.fresh("%range");
                writeln!(
                    out,
                    "  {} = insertvalue {} {}, i64 {}, 1",
                    dst, range_ty, with_start, end_val
                )
                .unwrap();
                Ok(dst)
            }
        }
    }

    fn emit_binary(
        &mut self,
        op: BinaryOp,
        left: &TypedExpr,
        right: &TypedExpr,
        result_ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let l = self.emit_expr(left, out)?;
        let r = self.emit_expr(right, out)?;
        let operand_ty = &left.ty;
        let _ = result_ty;
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul => {
                let dst = self.fresh("%b");
                match operand_ty {
                    Type::Int => {
                        let inst = match op {
                            BinaryOp::Add => "add",
                            BinaryOp::Sub => "sub",
                            _ => "mul",
                        };
                        writeln!(out, "  {} = {} i64 {}, {}", dst, inst, l, r).unwrap();
                    }
                    Type::Double | Type::Float => {
                        let lty = llvm_type(operand_ty);
                        let inst = match op {
                            BinaryOp::Add => "fadd",
                            BinaryOp::Sub => "fsub",
                            _ => "fmul",
                        };
                        writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                    }
                    other => {
                        return Err(CodegenError::Message(format!(
                            "unsupported arithmetic type '{}'",
                            other
                        )));
                    }
                }
                Ok(dst)
            }
            BinaryOp::Div | BinaryOp::Mod => match operand_ty {
                Type::Int => {
                    let id = self.loop_count;
                    self.loop_count += 1;
                    let ok_l = format!("divok{id}");
                    let bad_l = format!("divzero{id}");
                    let iszero = self.fresh("%dz");
                    writeln!(out, "  {} = icmp eq i64 {}, 0", iszero, r).unwrap();
                    writeln!(
                        out,
                        "  br i1 {}, label %{}, label %{}",
                        iszero, bad_l, ok_l
                    )
                    .unwrap();
                    writeln!(out, "{}:", bad_l).unwrap();
                    writeln!(out, "  call void @velo_panic_div_zero()").unwrap();
                    writeln!(out, "  unreachable").unwrap();
                    writeln!(out, "{}:", ok_l).unwrap();
                    let dst = self.fresh("%b");
                    let inst = if matches!(op, BinaryOp::Div) {
                        "sdiv"
                    } else {
                        "srem"
                    };
                    writeln!(out, "  {} = {} i64 {}, {}", dst, inst, l, r).unwrap();
                    Ok(dst)
                }
                Type::Double | Type::Float => {
                    let lty = llvm_type(operand_ty);
                    let inst = if matches!(op, BinaryOp::Div) {
                        "fdiv"
                    } else {
                        "frem"
                    };
                    let dst = self.fresh("%b");
                    writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                    Ok(dst)
                }
                other => Err(CodegenError::Message(format!(
                    "unsupported arithmetic type '{}'",
                    other
                ))),
            },
            BinaryOp::Eq | BinaryOp::Neq => {
                let eq = self.emit_value_eq(&l, &r, operand_ty, out)?;
                if matches!(op, BinaryOp::Neq) {
                    let dst = self.fresh("%ne");
                    writeln!(out, "  {} = xor i1 {}, 1", dst, eq).unwrap();
                    Ok(dst)
                } else {
                    Ok(eq)
                }
            }
            BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                let dst = self.fresh("%b");
                match operand_ty {
                    Type::Int => {
                        let pred = match op {
                            BinaryOp::Lt => "slt",
                            BinaryOp::Lte => "sle",
                            BinaryOp::Gt => "sgt",
                            _ => "sge",
                        };
                        writeln!(out, "  {} = icmp {} i64 {}, {}", dst, pred, l, r).unwrap();
                    }
                    Type::Double | Type::Float => {
                        let pred = match op {
                            BinaryOp::Lt => "olt",
                            BinaryOp::Lte => "ole",
                            BinaryOp::Gt => "ogt",
                            _ => "oge",
                        };
                        writeln!(
                            out,
                            "  {} = fcmp {} {} {}, {}",
                            dst,
                            pred,
                            llvm_type(operand_ty),
                            l,
                            r
                        )
                        .unwrap();
                    }
                    other => {
                        return Err(CodegenError::Message(format!(
                            "unsupported comparison type '{}'",
                            other
                        )));
                    }
                }
                Ok(dst)
            }
        }
    }

    fn emit_value_eq(
        &mut self,
        l: &str,
        r: &str,
        ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        match ty {
            Type::Int => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = icmp eq i64 {}, {}", dst, l, r).unwrap();
                Ok(dst)
            }
            Type::Double | Type::Float => {
                let dst = self.fresh("%eq");
                writeln!(
                    out,
                    "  {} = fcmp oeq {} {}, {}",
                    dst,
                    llvm_type(ty),
                    l,
                    r
                )
                .unwrap();
                Ok(dst)
            }
            Type::Bool => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = icmp eq i1 {}, {}", dst, l, r).unwrap();
                Ok(dst)
            }
            Type::String => {
                let dst = self.fresh("%seq");
                writeln!(
                    out,
                    "  {} = call i1 @velo_string_eq(%velo_string {}, %velo_string {})",
                    dst, l, r
                )
                .unwrap();
                Ok(dst)
            }
            Type::Optional(inner) => {
                let agg = llvm_type(ty);
                let l_has = self.fresh("%lh");
                writeln!(out, "  {} = extractvalue {} {}, 0", l_has, agg, l).unwrap();
                let r_has = self.fresh("%rh");
                writeln!(out, "  {} = extractvalue {} {}, 0", r_has, agg, r).unwrap();

                let l_payload = self.fresh("%lp");
                writeln!(out, "  {} = extractvalue {} {}, 1", l_payload, agg, l).unwrap();
                let r_payload = self.fresh("%rp");
                writeln!(out, "  {} = extractvalue {} {}, 1", r_payload, agg, r).unwrap();
                let payload_eq = self.emit_value_eq(&l_payload, &r_payload, inner, out)?;

                let both_has = self.fresh("%bh");
                writeln!(out, "  {} = and i1 {}, {}", both_has, l_has, r_has).unwrap();
                let payload_ok = self.fresh("%pok");
                writeln!(out, "  {} = and i1 {}, {}", payload_ok, both_has, payload_eq)
                    .unwrap();

                let either = self.fresh("%eh");
                writeln!(out, "  {} = or i1 {}, {}", either, l_has, r_has).unwrap();
                let both_nil = self.fresh("%bn");
                writeln!(out, "  {} = xor i1 {}, 1", both_nil, either).unwrap();

                let dst = self.fresh("%opt_eq");
                writeln!(out, "  {} = or i1 {}, {}", dst, both_nil, payload_ok).unwrap();
                Ok(dst)
            }
            _ => Err(CodegenError::Message(format!(
                "cannot compare values of type '{}'",
                ty
            ))),
        }
    }

    fn emit_nil_coalesce(
        &mut self,
        left: &TypedExpr,
        right: &TypedExpr,
        result_ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let opt = self.emit_expr(left, out)?;
        let opt_ty = llvm_type(&left.ty);
        let has = self.fresh("%has");
        writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();

        let id = self.if_count;
        self.if_count += 1;
        let some_l = format!("coalesce_some{id}");
        let none_l = format!("coalesce_none{id}");
        let end_l = format!("coalesce_end{id}");
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            has, some_l, none_l
        )
        .unwrap();

        writeln!(out, "{}:", some_l).unwrap();
        let some_val = if result_ty.is_optional() {
            opt.clone()
        } else {
            let v = self.fresh("%some");
            writeln!(out, "  {} = extractvalue {} {}, 1", v, opt_ty, opt).unwrap();
            v
        };
        writeln!(out, "  br label %{}", end_l).unwrap();

        writeln!(out, "{}:", none_l).unwrap();
        let none_val = self.emit_expr(right, out)?;
        writeln!(out, "  br label %{}", end_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        let dst = self.fresh("%coalesced");
        writeln!(
            out,
            "  {} = phi {} [ {}, %{} ], [ {}, %{} ]",
            dst,
            llvm_type(result_ty),
            some_val,
            some_l,
            none_val,
            none_l
        )
        .unwrap();
        Ok(dst)
    }

    fn emit_string_const(
        &mut self,
        s: &str,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let name = format!(".str{}", self.str_count);
        self.str_count += 1;
        self.str_consts.push((name.clone(), s.to_string()));
        let len = s.as_bytes().len() + 1;
        let ptr = self.fresh("%s");
        writeln!(
            out,
            "  {} = getelementptr inbounds [{} x i8], [{} x i8]* @{}, i64 0, i64 0",
            ptr, len, len, name
        )
        .unwrap();
        let s1 = self.fresh("%sv");
        writeln!(
            out,
            "  {} = insertvalue %velo_string undef, i8* {}, 0",
            s1, ptr
        )
        .unwrap();
        let s2 = self.fresh("%sv");
        writeln!(
            out,
            "  {} = insertvalue %velo_string {}, i64 {}, 1",
            s2,
            s1,
            s.as_bytes().len()
        )
        .unwrap();
        Ok(s2)
    }

    fn fresh(&mut self, prefix: &str) -> String {
        let n = self.tmp;
        self.tmp += 1;
        format!("{}{}", prefix, n)
    }

    fn declare(&mut self, name: String, var: VarInfo) {
        self.scopes.last_mut().unwrap().insert(name, var);
    }

    fn lookup(&self, name: &str) -> Option<VarInfo> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
}

impl Default for Codegen {
    fn default() -> Self {
        Self::new()
    }
}

fn llvm_type(t: &Type) -> String {
    match t {
        Type::Int => "i64".into(),
        Type::Double => "double".into(),
        Type::Float => "float".into(),
        Type::Bool => "i1".into(),
        Type::String => "%velo_string".into(),
        Type::Void => "void".into(),
        Type::Optional(inner) => format!("{{ i1, {} }}", llvm_type(inner)),
        Type::Range(inner) => format!("{{ {}, {} }}", llvm_type(inner), llvm_type(inner)),
        other => format!("; unsupported type: {other}"),
    }
}

fn default_value(t: &Type) -> String {
    match t {
        Type::Int => "0".into(),
        Type::Double | Type::Float => "0.0".into(),
        Type::Bool => "0".into(),
        Type::String | Type::Optional(_) | Type::Range(_) => "zeroinitializer".into(),
        Type::Void => String::new(),
        _ => "zeroinitializer".into(),
    }
}

fn format_float_const(v: f64) -> String {
    if v.is_nan() {
        return "0x7FF8000000000000".into();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() {
            "0xFFF0000000000000".into()
        } else {
            "0x7FF0000000000000".into()
        };
    }
    let mut text = format!("{v:?}");
    if !text.contains('.') && !text.contains('e') && !text.contains('E') {
        text.push_str(".0");
    }
    text
}

use std::collections::HashMap;
use thiserror::Error;
use velora_ast::*;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[line {line}, col {col}] {message}")]
pub struct SemaError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

#[derive(Clone)]
struct Symbol {
    ty: Type,
    mutable: bool,
}

#[derive(Clone)]
struct FuncSig {
    params: Vec<Type>,
    ret: Type,
}

pub struct Analyzer {
    scopes: Vec<HashMap<String, Symbol>>,
    functions: HashMap<String, FuncSig>,
    current_ret: Type,
}

impl Analyzer {
    pub fn new() -> Self {
        Self { scopes: vec![HashMap::new()], functions: HashMap::new(), current_ret: Type::Void }
    }

    pub fn analyze(&mut self, program: &Program) -> Result<(), SemaError> {
        for f in &program.functions {
            if self.functions.contains_key(&f.name) {
                return Err(err(f.span, format!("duplicate function '{}'", f.name)));
            }
            self.functions.insert(f.name.clone(), FuncSig {
                params: f.params.iter().map(|p| p.ty).collect(),
                ret: f.return_type,
            });
        }

        let has_main = self.functions.get("main").map(|m| m.params.is_empty() && matches!(m.ret, Type::Void | Type::Int)).unwrap_or(false);
        if !has_main {
            // find main for better error
            if let Some(f) = program.functions.iter().find(|f| f.name == "main") {
                return Err(err(f.span, "main must be declared as 'fn main()' or 'fn main() -> Int'".into()));
            }
            return Err(SemaError { message: "missing 'fn main()' entry point".into(), line: 1, col: 1 });
        }

        for f in &program.functions {
            self.check_function(f)?;
        }
        Ok(())
    }

    fn check_function(&mut self, f: &Function) -> Result<(), SemaError> {
        self.push_scope();
        self.current_ret = f.return_type;
        for p in &f.params {
            self.declare(&p.name, Symbol { ty: p.ty, mutable: false }, p.span)?;
        }
        self.check_block(&f.body)?;
        self.pop_scope();
        Ok(())
    }

    fn check_block(&mut self, block: &Block) -> Result<(), SemaError> {
        self.push_scope();
        for s in &block.statements {
            self.check_stmt(s)?;
        }
        self.pop_scope();
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), SemaError> {
        match stmt {
            Stmt::VarDecl { name, ty, init, span } => {
                let it = self.check_expr(init)?;
                expect_type(*ty, it, *span, "variable initializer type mismatch")?;
                self.declare(name, Symbol { ty: *ty, mutable: true }, *span)?;
            }
            Stmt::ConstDecl { name, ty, init, span } => {
                let it = self.check_expr(init)?;
                expect_type(*ty, it, *span, "const initializer type mismatch")?;
                self.declare(name, Symbol { ty: *ty, mutable: false }, *span)?;
            }
            Stmt::Assign { name, value, span } => {
                let sym = self.lookup(name).ok_or_else(|| err(*span, format!("undefined variable '{}'", name)))?.clone();
                if !sym.mutable {
                    return Err(err(*span, format!("cannot assign to const '{}'", name)));
                }
                let vt = self.check_expr(value)?;
                expect_type(sym.ty, vt, *span, "assignment type mismatch")?;
            }
            Stmt::If { cond, then_block, else_block, span } => {
                let ct = self.check_expr(cond)?;
                expect_type(Type::Bool, ct, *span, "if condition must be Bool")?;
                self.check_block(then_block)?;
                if let Some(eb) = else_block { self.check_block(eb)?; }
            }
            Stmt::While { cond, body, span } => {
                let ct = self.check_expr(cond)?;
                expect_type(Type::Bool, ct, *span, "while condition must be Bool")?;
                self.check_block(body)?;
            }
            Stmt::Show { value, span } => {
                let t = self.check_expr(value)?;
                if !matches!(t, Type::Int | Type::Bool | Type::String) {
                    return Err(err(*span, format!("show() does not support type '{}'", t)));
                }
            }
            Stmt::Return { value, span } => {
                match (self.current_ret, value) {
                    (Type::Void, None) => {}
                    (Type::Void, Some(_)) => return Err(err(*span, "void function should not return a value".into())),
                    (ret, Some(v)) => {
                        let vt = self.check_expr(v)?;
                        expect_type(ret, vt, *span, "return type mismatch")?;
                    }
                    (ret, None) => return Err(err(*span, format!("expected return value of type '{}'", ret))),
                }
            }
            Stmt::Expr(e) => { self.check_expr(e)?; }
        }
        Ok(())
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<Type, SemaError> {
        match expr {
            Expr::Int(_, _) => Ok(Type::Int),
            Expr::Bool(_, _) => Ok(Type::Bool),
            Expr::String(_, _) => Ok(Type::String),
            Expr::Ident(name, span) => {
                self.lookup(name).map(|s| s.ty).ok_or_else(|| err(*span, format!("undefined variable '{}'", name)))
            }
            Expr::Group(inner, _) => self.check_expr(inner),
            Expr::Unary { op, expr, span } => {
                let t = self.check_expr(expr)?;
                match op {
                    UnaryOp::Not => { expect_type(Type::Bool, t, *span, "'!' requires Bool")?; Ok(Type::Bool) }
                    UnaryOp::Neg => { expect_type(Type::Int, t, *span, "unary '-' requires Int")?; Ok(Type::Int) }
                }
            }
            Expr::Binary { op, left, right, span } => {
                let lt = self.check_expr(left)?;
                let rt = self.check_expr(right)?;
                match op {
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                        expect_type(Type::Int, lt, *span, "arithmetic operands must be Int")?;
                        expect_type(Type::Int, rt, *span, "arithmetic operands must be Int")?;
                        Ok(Type::Int)
                    }
                    BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                        expect_type(Type::Int, lt, *span, "comparison operands must be Int")?;
                        expect_type(Type::Int, rt, *span, "comparison operands must be Int")?;
                        Ok(Type::Bool)
                    }
                    BinaryOp::Eq | BinaryOp::Neq => {
                        if lt != rt || !matches!(lt, Type::Int | Type::Bool | Type::String) {
                            return Err(err(*span, format!("cannot compare '{}' and '{}'", lt, rt)));
                        }
                        Ok(Type::Bool)
                    }
                }
            }
            Expr::Call { callee, args, span } => {
                let sig = self.functions.get(callee).ok_or_else(|| err(*span, format!("undefined function '{}'", callee)))?.clone();
                if sig.params.len() != args.len() {
                    return Err(err(*span, format!("function '{}' expects {} args, got {}", callee, sig.params.len(), args.len())));
                }
                for (i, arg) in args.iter().enumerate() {
                    let at = self.check_expr(arg)?;
                    expect_type(sig.params[i], at, arg.span(), &format!("argument {} type mismatch", i + 1))?;
                }
                Ok(sig.ret)
            }
        }
    }

    fn push_scope(&mut self) { self.scopes.push(HashMap::new()); }
    fn pop_scope(&mut self) { self.scopes.pop(); }

    fn declare(&mut self, name: &str, sym: Symbol, span: Span) -> Result<(), SemaError> {
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            return Err(err(span, format!("duplicate declaration '{}'", name)));
        }
        scope.insert(name.to_string(), sym);
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        for s in self.scopes.iter().rev() {
            if let Some(sym) = s.get(name) { return Some(sym); }
        }
        None
    }
}

impl Default for Analyzer { fn default() -> Self { Self::new() } }

fn expect_type(expected: Type, got: Type, span: Span, msg: &str) -> Result<(), SemaError> {
    if expected == got { Ok(()) } else { Err(err(span, format!("{msg}: expected '{}', found '{}'", expected, got))) }
}

fn err(span: Span, message: String) -> SemaError {
    SemaError { message, line: span.line, col: span.col }
}

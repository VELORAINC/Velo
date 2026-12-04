use std::collections::HashMap;
use thiserror::Error;
use velo_ast::*;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[{code}] [line {line}, col {col}] {message}")]
pub struct SemaError {
    pub code: &'static str,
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
    loop_depth: usize,
}

impl Analyzer {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            current_ret: Type::Void,
            loop_depth: 0,
        }
    }

    pub fn analyze(&mut self, program: &Program) -> Result<TypedProgram, SemaError> {
        for f in &program.functions {
            if self.functions.contains_key(&f.name) {
                return Err(err(f.span, format!("duplicate function '{}'", f.name)));
            }
            self.functions.insert(
                f.name.clone(),
                FuncSig {
                    params: f.params.iter().map(|p| p.ty.clone()).collect(),
                    ret: f.return_type.clone(),
                },
            );
        }

        let has_main = self
            .functions
            .get("main")
            .map(|m| m.params.is_empty() && matches!(m.ret, Type::Void | Type::Int))
            .unwrap_or(false);
        if !has_main {
            if let Some(f) = program.functions.iter().find(|f| f.name == "main") {
                return Err(err_code(
                    f.span,
                    "main must be declared as 'fn main()' or 'fn main() => Int'",
                    "E3005",
                ));
            }
            return Err(SemaError {
                code: "E3005",
                message: "missing 'fn main()' entry point".into(),
                line: 1,
                col: 1,
            });
        }

        let mut functions = Vec::new();
        for f in &program.functions {
            functions.push(self.check_function(f)?);
        }
        Ok(TypedProgram { functions })
    }

    fn check_function(&mut self, f: &Function) -> Result<TypedFunction, SemaError> {
        self.push_scope();
        self.current_ret = f.return_type.clone();
        for p in &f.params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: false,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&f.body)?;
        if f.return_type != Type::Void && !block_always_returns(&f.body) {
            return Err(err_code(
                f.span,
                format!(
                    "function '{}' must return a value of type '{}' on every path",
                    f.name, f.return_type
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        Ok(TypedFunction {
            name: f.name.clone(),
            params: f
                .params
                .iter()
                .map(|p| TypedParam {
                    name: p.name.clone(),
                    ty: p.ty.clone(),
                    span: p.span,
                })
                .collect(),
            return_type: f.return_type.clone(),
            body,
            span: f.span,
        })
    }

    fn check_block(&mut self, block: &Block) -> Result<TypedBlock, SemaError> {
        self.push_scope();
        let mut statements = Vec::new();
        for s in &block.statements {
            statements.push(self.check_stmt(s)?);
        }
        self.pop_scope();
        Ok(TypedBlock {
            statements,
            span: block.span,
        })
    }

    fn check_block_with_binding(
        &mut self,
        block: &Block,
        name: &str,
        sym: Symbol,
        span: Span,
    ) -> Result<TypedBlock, SemaError> {
        self.push_scope();
        self.declare(name, sym, span)?;
        let mut statements = Vec::new();
        for s in &block.statements {
            statements.push(self.check_stmt(s)?);
        }
        self.pop_scope();
        Ok(TypedBlock {
            statements,
            span: block.span,
        })
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<TypedStmt, SemaError> {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                init,
                span,
            } => {
                let (init, ty) = self.check_decl_init(init, ty.as_ref(), *span)?;
                self.declare(
                    name,
                    Symbol {
                        ty: ty.clone(),
                        mutable: true,
                    },
                    *span,
                )?;
                Ok(TypedStmt::VarDecl {
                    name: name.clone(),
                    ty,
                    init,
                    mutable: true,
                    span: *span,
                })
            }
            Stmt::ConstDecl {
                name,
                ty,
                init,
                span,
            } => {
                let (init, ty) = self.check_decl_init(init, ty.as_ref(), *span)?;
                self.declare(
                    name,
                    Symbol {
                        ty: ty.clone(),
                        mutable: false,
                    },
                    *span,
                )?;
                Ok(TypedStmt::VarDecl {
                    name: name.clone(),
                    ty,
                    init,
                    mutable: false,
                    span: *span,
                })
            }
            Stmt::Assign { name, value, span } => {
                let sym = self
                    .lookup(name)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined variable '{}'", name), "E3002")
                    })?
                    .clone();
                if !sym.mutable {
                    return Err(err_code(
                        *span,
                        format!("cannot assign to const '{}'", name),
                        "E3004",
                    ));
                }
                let value = self.check_expr_expected(value, Some(&sym.ty))?;
                let value = self.coerce_expr(value, &sym.ty)?;
                Ok(TypedStmt::Assign {
                    name: name.clone(),
                    value,
                    span: *span,
                })
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
                span,
            } => {
                let cond = self.check_expr(cond)?;
                expect_type(Type::Bool, cond.ty.clone(), *span, "if condition must be Bool")?;
                let then_block = self.check_block(then_block)?;
                let else_block = match else_block {
                    Some(eb) => Some(self.check_block(eb)?),
                    None => None,
                };
                Ok(TypedStmt::If {
                    cond,
                    then_block,
                    else_block,
                    span: *span,
                })
            }
            Stmt::IfLet {
                name,
                mutable,
                value,
                then_block,
                else_block,
                span,
            } => {
                let value = self.check_expr(value)?;
                let binding_ty = match value.ty.unwrapped() {
                    Some(inner) => inner.clone(),
                    None => {
                        return Err(err_code(
                            *span,
                            format!(
                                "optional binding requires an optional value, found '{}'",
                                value.ty
                            ),
                            "E3012",
                        ))
                    }
                };
                let then_block = self.check_block_with_binding(
                    then_block,
                    name,
                    Symbol {
                        ty: binding_ty.clone(),
                        mutable: *mutable,
                    },
                    *span,
                )?;
                let else_block = match else_block {
                    Some(eb) => Some(self.check_block(eb)?),
                    None => None,
                };
                Ok(TypedStmt::IfLet {
                    name: name.clone(),
                    mutable: *mutable,
                    ty: binding_ty,
                    value,
                    then_block,
                    else_block,
                    span: *span,
                })
            }
            Stmt::While { cond, body, span } => {
                let cond = self.check_expr(cond)?;
                expect_type(Type::Bool, cond.ty.clone(), *span, "while condition must be Bool")?;
                self.loop_depth += 1;
                let body = self.check_block(body);
                self.loop_depth -= 1;
                Ok(TypedStmt::While {
                    cond,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::ForIn {
                name,
                iterable,
                body,
                span,
            } => {
                let iterable = self.check_expr(iterable)?;
                let element_ty = match &iterable.ty {
                    Type::Range(inner) if inner.as_ref() == &Type::Int => Type::Int,
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "'for-in' requires a range of Int, found '{}'",
                                other
                            ),
                            "E3015",
                        ))
                    }
                };
                self.loop_depth += 1;
                let body = self.check_block_with_binding(
                    body,
                    name,
                    Symbol {
                        ty: element_ty.clone(),
                        mutable: false,
                    },
                    *span,
                );
                self.loop_depth -= 1;
                Ok(TypedStmt::ForIn {
                    name: name.clone(),
                    ty: element_ty,
                    iterable,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::Break(span) => {
                if self.loop_depth == 0 {
                    return Err(err_code(*span, "'break' outside of a loop", "E3016"));
                }
                Ok(TypedStmt::Break(*span))
            }
            Stmt::Continue(span) => {
                if self.loop_depth == 0 {
                    return Err(err_code(*span, "'continue' outside of a loop", "E3016"));
                }
                Ok(TypedStmt::Continue(*span))
            }
            Stmt::Show { value, span } => {
                let value = self.check_expr(value)?;
                ensure_printable(&value.ty, *span)?;
                Ok(TypedStmt::Show {
                    value,
                    span: *span,
                })
            }
            Stmt::Return { value, span } => {
                match (self.current_ret.clone(), value) {
                    (Type::Void, None) => Ok(TypedStmt::Return {
                        value: None,
                        span: *span,
                    }),
                    (Type::Void, Some(_)) => Err(err(
                        *span,
                        "void function should not return a value".into(),
                    )),
                    (ret, Some(v)) => {
                        let value = self.check_expr_expected(v, Some(&ret))?;
                        let value = self.coerce_expr(value, &ret)?;
                        Ok(TypedStmt::Return {
                            value: Some(value),
                            span: *span,
                        })
                    }
                    (ret, None) => Err(err(
                        *span,
                        format!("expected return value of type '{}'", ret),
                    )),
                }
            }
            Stmt::Expr(e) => Ok(TypedStmt::Expr(self.check_expr(e)?)),
        }
    }

    fn check_decl_init(
        &mut self,
        init: &Expr,
        annotation: Option<&Type>,
        span: Span,
    ) -> Result<(TypedExpr, Type), SemaError> {
        if let Some(ty) = annotation {
            let expr = self.check_expr_expected(init, Some(ty))?;
            let expr = self.coerce_expr(expr, ty)?;
            return Ok((expr, ty.clone()));
        }

        let expr = self.check_expr(init)?;
        if expr.ty == Type::Void {
            return Err(err_code(
                span,
                "cannot infer the type of this declaration",
                "E3014",
            ));
        }
        let ty = expr.ty.clone();
        Ok((expr, ty))
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<TypedExpr, SemaError> {
        self.check_expr_expected(expr, None)
    }

    fn check_expr_expected(
        &mut self,
        expr: &Expr,
        expected: Option<&Type>,
    ) -> Result<TypedExpr, SemaError> {
        match expr {
            Expr::Int(v, span) => Ok(typed(TypedExprKind::Int(*v), Type::Int, *span)),
            Expr::Float(v, span) => Ok(typed(TypedExprKind::Float(*v), Type::Double, *span)),
            Expr::Bool(v, span) => Ok(typed(TypedExprKind::Bool(*v), Type::Bool, *span)),
            Expr::String(v, span) => Ok(typed(
                TypedExprKind::String(v.clone()),
                Type::String,
                *span,
            )),
            Expr::Nil(span) => match expected {
                Some(ty) if ty.is_optional() => Ok(TypedExpr {
                    kind: TypedExprKind::Nil,
                    ty: ty.clone(),
                    span: *span,
                }),
                Some(ty) => Err(err_code(
                    *span,
                    format!("'nil' requires an optional type, found '{}'", ty),
                    "E3010",
                )),
                None => Err(err_code(
                    *span,
                    "cannot infer the type of 'nil'; add an optional type annotation",
                    "E3010",
                )),
            },
            Expr::Ident(name, span) => {
                let sym = self.lookup(name).ok_or_else(|| {
                    err_code(*span, format!("undefined variable '{}'", name), "E3002")
                })?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Ident(name.clone()),
                    ty: sym.ty.clone(),
                    span: *span,
                })
            }
            Expr::Group(inner, span) => {
                let inner = self.check_expr_expected(inner, expected)?;
                let ty = inner.ty.clone();
                Ok(TypedExpr {
                    kind: TypedExprKind::Group(Box::new(inner)),
                    ty,
                    span: *span,
                })
            }
            Expr::Unary { op, expr, span } => {
                let inner = self.check_expr(expr)?;
                let ty = match op {
                    UnaryOp::Not => {
                        expect_type(Type::Bool, inner.ty.clone(), *span, "'!' requires Bool")?;
                        Type::Bool
                    }
                    UnaryOp::Neg => match inner.ty {
                        Type::Int => Type::Int,
                        Type::Double => Type::Double,
                        Type::Float => Type::Float,
                        _ => {
                            return Err(err_code(
                                *span,
                                format!("unary '-' requires a numeric type, found '{}'", inner.ty),
                                "E3003",
                            ))
                        }
                    },
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::Unary {
                        op: *op,
                        expr: Box::new(inner),
                    },
                    ty,
                    span: *span,
                })
            }
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => self.check_binary(*op, left, right, *span),
            Expr::ForceUnwrap(inner, span) => {
                let inner = self.check_expr(inner)?;
                let ty = match inner.ty.unwrapped() {
                    Some(inner_ty) => inner_ty.clone(),
                    None => {
                        return Err(err_code(
                            *span,
                            format!("cannot force-unwrap non-optional type '{}'", inner.ty),
                            "E3011",
                        ))
                    }
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::ForceUnwrap(Box::new(inner)),
                    ty,
                    span: *span,
                })
            }
            Expr::NilCoalesce { left, right, span } => {
                self.check_nil_coalesce(left, right, *span)
            }
            Expr::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                let start = self.check_expr_expected(start, Some(&Type::Int))?;
                let start = self.coerce_expr(start, &Type::Int)?;
                let end = self.check_expr_expected(end, Some(&Type::Int))?;
                let end = self.coerce_expr(end, &Type::Int)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Range {
                        start: Box::new(start),
                        end: Box::new(end),
                        inclusive: *inclusive,
                    },
                    ty: Type::Range(Box::new(Type::Int)),
                    span: *span,
                })
            }
            Expr::Call {
                callee,
                args,
                span,
            } => {
                let sig = self
                    .functions
                    .get(callee)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined function '{}'", callee), "E3006")
                    })?
                    .clone();
                if sig.params.len() != args.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "function '{}' expects {} args, got {}",
                            callee,
                            sig.params.len(),
                            args.len()
                        ),
                        "E3007",
                    ));
                }
                let mut typed_args = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let expected = sig.params[i].clone();
                    let arg = self.check_expr_expected(arg, Some(&expected))?;
                    let arg = self.coerce_expr(arg, &expected)?;
                    typed_args.push(arg);
                }
                Ok(TypedExpr {
                    kind: TypedExprKind::Call {
                        callee: callee.clone(),
                        args: typed_args,
                    },
                    ty: sig.ret,
                    span: *span,
                })
            }
        }
    }

    fn check_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                let (l, r, ty) = self.check_numeric_operands(left, right, span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty,
                    span,
                })
            }
            BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                let (l, r, _) = self.check_numeric_operands(left, right, span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty: Type::Bool,
                    span,
                })
            }
            BinaryOp::Eq | BinaryOp::Neq => {
                let (l, r) = self.check_equality_operands(left, right, span)?;
                let common = common_type(&l.ty, &r.ty).ok_or_else(|| {
                    err_code(
                        span,
                        format!("cannot compare '{}' and '{}'", l.ty, r.ty),
                        "E3003",
                    )
                })?;
                if !is_comparable(&common) {
                    return Err(err_code(
                        span,
                        format!("cannot compare values of type '{}'", common),
                        "E3003",
                    ));
                }
                let l = self.coerce_expr(l, &common)?;
                let r = self.coerce_expr(r, &common)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty: Type::Bool,
                    span,
                })
            }
        }
    }

    fn check_numeric_operands(
        &mut self,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<(TypedExpr, TypedExpr, Type), SemaError> {
        let l = self.check_expr(left)?;
        let r = self.check_expr(right)?;
        let ty = common_numeric_type(&l.ty, &r.ty).ok_or_else(|| {
            err_code(
                span,
                format!(
                    "arithmetic operands must be numeric of the same kind, found '{}' and '{}'",
                    l.ty, r.ty
                ),
                "E3003",
            )
        })?;
        let l = self.coerce_expr(l, &ty)?;
        let r = self.coerce_expr(r, &ty)?;
        Ok((l, r, ty))
    }

    fn check_equality_operands(
        &mut self,
        left: &Expr,
        right: &Expr,
        _span: Span,
    ) -> Result<(TypedExpr, TypedExpr), SemaError> {
        // `nil` has no intrinsic type, so use the other side as context.
        if matches!(left, Expr::Nil(_)) {
            let r = self.check_expr(right)?;
            let expected = r.ty.clone();
            let l = self.check_expr_expected(left, Some(&expected))?;
            return Ok((l, r));
        }
        let l = self.check_expr(left)?;
        if matches!(right, Expr::Nil(_)) {
            let expected = l.ty.clone();
            let r = self.check_expr_expected(right, Some(&expected))?;
            return Ok((l, r));
        }
        let r = self.check_expr(right)?;
        Ok((l, r))
    }

    fn check_nil_coalesce(
        &mut self,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if matches!(left, Expr::Nil(_)) {
            let r = self.check_expr(right)?;
            let left_ty = Type::optional(r.ty.clone());
            let l = self.check_expr_expected(left, Some(&left_ty))?;
            let result_ty = r.ty.clone();
            let r = self.coerce_expr(r, &result_ty)?;
            return Ok(TypedExpr {
                kind: TypedExprKind::NilCoalesce {
                    left: Box::new(l),
                    right: Box::new(r),
                },
                ty: result_ty,
                span,
            });
        }

        let l = self.check_expr(left)?;
        let inner = match l.ty.unwrapped() {
            Some(inner) => inner.clone(),
            None => {
                return Err(err_code(
                    span,
                    format!(
                        "left operand of '??' must be optional, found '{}'",
                        l.ty
                    ),
                    "E3013",
                ))
            }
        };
        let r = self.check_expr_expected(right, Some(&inner))?;
        let result_ty = if r.ty.is_optional() {
            r.ty.clone()
        } else {
            inner
        };
        let r = self.coerce_expr(r, &result_ty)?;
        Ok(TypedExpr {
            kind: TypedExprKind::NilCoalesce {
                left: Box::new(l),
                right: Box::new(r),
            },
            ty: result_ty,
            span,
        })
    }

    fn coerce_expr(&self, expr: TypedExpr, expected: &Type) -> Result<TypedExpr, SemaError> {
        if &expr.ty == expected {
            return Ok(expr);
        }
        let span = expr.span;
        // Numeric literals are polymorphic in Swift. Only literals can convert
        // implicitly; variables keep their declared type.
        match (expected, &expr.kind) {
            (Type::Double, TypedExprKind::Int(v)) => {
                return Ok(typed(
                    TypedExprKind::Float(*v as f64),
                    Type::Double,
                    span,
                ))
            }
            (Type::Float, TypedExprKind::Int(v)) => {
                return Ok(typed(
                    TypedExprKind::Float(*v as f64),
                    Type::Float,
                    span,
                ))
            }
            (Type::Float, TypedExprKind::Float(v)) if expr.ty == Type::Double => {
                return Ok(typed(
                    TypedExprKind::Float(*v),
                    Type::Float,
                    span,
                ))
            }
            _ => {}
        }
        if let Type::Optional(inner) = expected {
            if is_assignable(expected, &expr.ty) {
                let inner_expr = if &expr.ty == inner.as_ref() {
                    expr.clone()
                } else {
                    self.coerce_expr(expr.clone(), inner)?
                };
                return Ok(TypedExpr {
                    kind: TypedExprKind::InjectOptional(Box::new(inner_expr)),
                    ty: expected.clone(),
                    span: expr.span,
                });
            }
        }
        Err(err_code(
            expr.span,
            format!("type mismatch: expected '{}', found '{}'", expected, expr.ty),
            "E3003",
        ))
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: &str, sym: Symbol, span: Span) -> Result<(), SemaError> {
        if self.lookup(name).is_some() {
            return Err(err_code(
                span,
                format!("duplicate declaration '{}'", name),
                "E3008",
            ));
        }
        self.scopes.last_mut().unwrap().insert(name.to_string(), sym);
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        for s in self.scopes.iter().rev() {
            if let Some(sym) = s.get(name) {
                return Some(sym);
            }
        }
        None
    }
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

fn typed(kind: TypedExprKind, ty: Type, span: Span) -> TypedExpr {
    TypedExpr { kind, ty, span }
}

fn common_type(a: &Type, b: &Type) -> Option<Type> {
    if a == b {
        return Some(a.clone());
    }
    if let Some(ty) = common_numeric_type(a, b) {
        return Some(ty);
    }
    match (a, b) {
        (Type::Optional(inner), other) if inner.as_ref() == other => Some(a.clone()),
        (other, Type::Optional(inner)) if inner.as_ref() == other => Some(b.clone()),
        (Type::Optional(a_inner), Type::Optional(b_inner)) if a_inner == b_inner => Some(a.clone()),
        _ => None,
    }
}

fn common_numeric_type(a: &Type, b: &Type) -> Option<Type> {
    let is_numeric = |t: &Type| matches!(t, Type::Int | Type::Double | Type::Float);
    if !is_numeric(a) || !is_numeric(b) {
        return None;
    }
    if a == b {
        return Some(a.clone());
    }
    if matches!(a, Type::Double) || matches!(b, Type::Double) {
        return Some(Type::Double);
    }
    Some(Type::Float)
}

fn is_comparable(ty: &Type) -> bool {
    match ty {
        Type::Int | Type::Double | Type::Float | Type::Bool | Type::String => true,
        Type::Optional(inner) => is_comparable(inner),
        _ => false,
    }
}

fn is_assignable(expected: &Type, got: &Type) -> bool {
    if expected == got {
        return true;
    }
    if let Type::Optional(inner) = expected {
        if got.is_optional() {
            return false;
        }
        return is_assignable(inner, got);
    }
    false
}

fn ensure_printable(ty: &Type, span: Span) -> Result<(), SemaError> {
    match ty {
        Type::Int | Type::Double | Type::Float | Type::Bool | Type::String => Ok(()),
        Type::Optional(inner)
            if matches!(
                inner.as_ref(),
                Type::Int | Type::Double | Type::Float | Type::Bool | Type::String
            ) =>
        {
            Ok(())
        }
        _ => Err(err(span, format!("show() does not support type '{}'", ty))),
    }
}

fn block_always_returns(block: &Block) -> bool {
    match block.statements.last() {
        Some(Stmt::Return { .. }) => true,
        Some(Stmt::If {
            then_block,
            else_block: Some(else_block),
            ..
        })
        | Some(Stmt::IfLet {
            then_block,
            else_block: Some(else_block),
            ..
        }) => block_always_returns(then_block) && block_always_returns(else_block),
        _ => false,
    }
}

fn expect_type(expected: Type, got: Type, span: Span, msg: &str) -> Result<(), SemaError> {
    if is_assignable(&expected, &got) {
        Ok(())
    } else {
        Err(err_code(
            span,
            format!("{msg}: expected '{}', found '{}'", expected, got),
            "E3003",
        ))
    }
}

fn err(span: Span, message: String) -> SemaError {
    err_code(span, message, "E3001")
}

fn err_code(span: Span, message: impl Into<String>, code: &'static str) -> SemaError {
    SemaError {
        code,
        message: message.into(),
        line: span.line,
        col: span.col,
    }
}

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

#[derive(Clone)]
struct LabelFrame {
    name: String,
    is_loop: bool,
}

pub struct Analyzer {
    scopes: Vec<HashMap<String, Symbol>>,
    functions: HashMap<String, FuncSig>,
    aliases: HashMap<String, Type>,
    current_ret: Type,
    loop_depth: usize,
    match_depth: usize,
    labels: Vec<LabelFrame>,
}

impl Analyzer {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            aliases: HashMap::new(),
            current_ret: Type::Void,
            loop_depth: 0,
            match_depth: 0,
            labels: Vec::new(),
        }
    }

    pub fn analyze(&mut self, program: &Program) -> Result<TypedProgram, SemaError> {
        for a in &program.aliases {
            if builtin_type(&a.name).is_some() {
                return Err(err_code(
                    a.span,
                    format!("cannot redefine built-in type '{}'", a.name),
                    "E3019",
                ));
            }
            self.aliases.insert(a.name.clone(), a.ty.clone());
        }
        for a in &program.aliases {
            if self.aliases.contains_key(&a.name) {
                self.resolve_type(&a.ty, a.span)?;
            }
        }

        for f in &program.functions {
            if self.functions.contains_key(&f.name) {
                return Err(err(f.span, format!("duplicate function '{}'", f.name)));
            }
            let params = f
                .params
                .iter()
                .map(|p| self.resolve_type(&p.ty, p.span))
                .collect::<Result<Vec<_>, _>>()?;
            let ret = self.resolve_type(&f.return_type, f.span)?;
            self.functions.insert(
                f.name.clone(),
                FuncSig { params, ret },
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
        let return_type = self.resolve_type(&f.return_type, f.span)?;
        let mut params = Vec::new();
        for p in &f.params {
            params.push(TypedParam {
                name: p.name.clone(),
                ty: self.resolve_type(&p.ty, p.span)?,
                span: p.span,
            });
        }

        self.push_scope();
        self.current_ret = return_type.clone();
        for p in &params {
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
        if return_type != Type::Void && !block_always_returns(&f.body) {
            return Err(err_code(
                f.span,
                format!(
                    "function '{}' must return a value of type '{}' on every path",
                    f.name, return_type
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        Ok(TypedFunction {
            name: f.name.clone(),
            params,
            return_type,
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
        self.check_block_with_bindings(block, &[(name.to_string(), sym)], span)
    }

    fn check_block_with_bindings(
        &mut self,
        block: &Block,
        bindings: &[(String, Symbol)],
        span: Span,
    ) -> Result<TypedBlock, SemaError> {
        self.push_scope();
        for (name, sym) in bindings {
            if let Err(e) = self.declare(name, sym.clone(), span) {
                self.pop_scope();
                return Err(e);
            }
        }
        let mut statements = Vec::new();
        for s in &block.statements {
            match self.check_stmt(s) {
                Ok(stmt) => statements.push(stmt),
                Err(e) => {
                    self.pop_scope();
                    return Err(e);
                }
            }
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
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let (init, ty) = self.check_decl_init(init, annotation.as_ref(), *span)?;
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
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let (init, ty) = self.check_decl_init(init, annotation.as_ref(), *span)?;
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
            Stmt::TupleDecl {
                names,
                ty,
                init,
                mutable,
                span,
            } => {
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let init = match &annotation {
                    Some(expected) => {
                        let value = self.check_expr_expected(init, Some(expected))?;
                        self.coerce_expr(value, expected)?
                    }
                    None => self.check_expr(init)?,
                };
                let elem_types = match &init.ty {
                    Type::Tuple(items) => items.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("tuple declaration requires a tuple, found '{}'", other),
                            "E3020",
                        ))
                    }
                };
                if elem_types.len() != names.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "tuple declaration expects {} names, found {}",
                            elem_types.len(),
                            names.len()
                        ),
                        "E3020",
                    ));
                }
                for (name, elem) in names.iter().zip(elem_types.iter()) {
                    self.declare(
                        name,
                        Symbol {
                            ty: elem.clone(),
                            mutable: *mutable,
                        },
                        *span,
                    )?;
                }
                Ok(TypedStmt::TupleDecl {
                    names: names.clone(),
                    types: elem_types,
                    init,
                    mutable: *mutable,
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
            Stmt::IndexAssign {
                base,
                index,
                value,
                span,
            } => {
                let sym = self
                    .lookup(base)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined variable '{}'", base), "E3002")
                    })?
                    .clone();
                if !sym.mutable {
                    return Err(err_code(
                        *span,
                        format!("cannot assign to const '{}'", base),
                        "E3004",
                    ));
                }
                let base_ty = sym.ty.clone();
                let raw_index = self.check_expr(index)?;
                let (index, value) = match &base_ty {
                    Type::Array(elem) => {
                        let idx = self.coerce_expr(raw_index, &Type::Int)?;
                        let value = self.check_expr_expected(value, Some(elem))?;
                        (idx, self.coerce_expr(value, elem)?)
                    }
                    Type::Dictionary(key, val) => {
                        let idx = self.coerce_expr(raw_index, key)?;
                        let value = self.check_expr_expected(value, Some(val))?;
                        (idx, self.coerce_expr(value, val)?)
                    }
                    other => {
                        return Err(err_code(
                            *span,
                            format!("type '{}' does not support subscript assignment", other),
                            "E3021",
                        ))
                    }
                };
                Ok(TypedStmt::IndexAssign {
                    base: base.clone(),
                    base_ty,
                    index,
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
            Stmt::While {
                label,
                cond,
                body,
                span,
            } => {
                let cond = self.check_expr(cond)?;
                expect_type(Type::Bool, cond.ty.clone(), *span, "while condition must be Bool")?;
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block(body);
                self.pop_label(label);
                self.loop_depth -= 1;
                Ok(TypedStmt::While {
                    label: label.clone(),
                    cond,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::RepeatWhile {
                label,
                body,
                cond,
                span,
            } => {
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block(body);
                self.pop_label(label);
                self.loop_depth -= 1;
                let body = body?;
                let cond = self.check_expr(cond)?;
                expect_type(
                    Type::Bool,
                    cond.ty.clone(),
                    *span,
                    "repeat-while condition must be Bool",
                )?;
                Ok(TypedStmt::RepeatWhile {
                    label: label.clone(),
                    body,
                    cond,
                    span: *span,
                })
            }
            Stmt::ForIn {
                label,
                bindings,
                iterable,
                body,
                span,
            } => {
                let iterable = self.check_expr(iterable)?;
                let binding_tys = match &iterable.ty {
                    Type::Range(inner) if inner.as_ref() == &Type::Int => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a range loop binds exactly one variable",
                                "E3015",
                            ));
                        }
                        vec![Type::Int]
                    }
                    Type::Array(elem) => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a List loop binds exactly one variable",
                                "E3015",
                            ));
                        }
                        vec![elem.as_ref().clone()]
                    }
                    Type::String => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a String loop binds exactly one Character",
                                "E3015",
                            ));
                        }
                        vec![Type::Character]
                    }
                    Type::Dictionary(key, value) => match bindings.len() {
                        2 => vec![key.as_ref().clone(), value.as_ref().clone()],
                        1 => vec![Type::Tuple(vec![
                            key.as_ref().clone(),
                            value.as_ref().clone(),
                        ])],
                        _ => {
                            return Err(err_code(
                                *span,
                                "a Map loop binds either one tuple or two variables, e.g. for (key, value) in map",
                                "E3015",
                            ))
                        }
                    },
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "'for-in' requires a range of Int, a List, a Map, or a String, found '{}'",
                                other
                            ),
                            "E3015",
                        ))
                    }
                };
                let symbols: Vec<(String, Symbol)> = bindings
                    .iter()
                    .cloned()
                    .zip(binding_tys.iter().cloned())
                    .map(|(name, ty)| (name, Symbol { ty, mutable: false }))
                    .collect();
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block_with_bindings(body, &symbols, *span);
                self.pop_label(label);
                self.loop_depth -= 1;
                Ok(TypedStmt::ForIn {
                    label: label.clone(),
                    bindings: bindings.clone(),
                    binding_tys,
                    iterable,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::Match {
                label,
                subject,
                arms,
                span,
            } => {
                let subject = self.check_expr(subject)?;
                let subject_ty = subject.ty.clone();
                let arm_count = arms.len();

                self.match_depth += 1;
                self.push_label(label, false);
                let mut typed_arms = Vec::new();
                for (index, arm) in arms.iter().enumerate() {
                    let mut patterns = Vec::new();
                    for pattern in &arm.patterns {
                        match self.check_pattern(pattern, &subject_ty) {
                            Ok(typed) => patterns.push(typed),
                            Err(e) => {
                                self.pop_label(label);
                                self.match_depth -= 1;
                                return Err(e);
                            }
                        }
                    }
                    let body = match self.check_block(&arm.body) {
                        Ok(body) => body,
                        Err(e) => {
                            self.pop_label(label);
                            self.match_depth -= 1;
                            return Err(e);
                        }
                    };
                    if index + 1 == arm_count && block_contains_fallthrough(&body) {
                        self.pop_label(label);
                        self.match_depth -= 1;
                        return Err(err_code(
                            arm.span,
                            "'fallthrough' cannot appear in the last match arm",
                            "E3025",
                        ));
                    }
                    typed_arms.push(TypedMatchArm {
                        patterns,
                        is_default: arm.is_default,
                        body,
                        span: arm.span,
                    });
                }
                self.pop_label(label);
                self.match_depth -= 1;

                if !match_is_exhaustive(&subject_ty, &typed_arms) {
                    return Err(err_code(
                        *span,
                        format!(
                            "match on '{}' is not exhaustive; add a 'default' arm or a 'when _' catch-all",
                            subject_ty
                        ),
                        "E3027",
                    ));
                }

                Ok(TypedStmt::Match {
                    label: label.clone(),
                    subject,
                    arms: typed_arms,
                    span: *span,
                })
            }
            Stmt::Break { label, span } => {
                if let Some(name) = label {
                    if !self.labels.iter().any(|frame| &frame.name == name) {
                        return Err(err_code(
                            *span,
                            format!("no enclosing loop or match labeled '{}'", name),
                            "E3016",
                        ));
                    }
                } else if self.loop_depth == 0 && self.match_depth == 0 {
                    return Err(err_code(
                        *span,
                        "'break' outside of a loop or match",
                        "E3016",
                    ));
                }
                Ok(TypedStmt::Break {
                    label: label.clone(),
                    span: *span,
                })
            }
            Stmt::Continue { label, span } => {
                if let Some(name) = label {
                    let frame = self
                        .labels
                        .iter()
                        .rev()
                        .find(|frame| &frame.name == name);
                    match frame {
                        Some(frame) if frame.is_loop => {}
                        Some(_) => {
                            return Err(err_code(
                                *span,
                                format!("'continue' target '{}' is not a loop", name),
                                "E3016",
                            ))
                        }
                        None => {
                            return Err(err_code(
                                *span,
                                format!("no enclosing loop labeled '{}'", name),
                                "E3016",
                            ))
                        }
                    }
                } else if self.loop_depth == 0 {
                    return Err(err_code(*span, "'continue' outside of a loop", "E3016"));
                }
                Ok(TypedStmt::Continue {
                    label: label.clone(),
                    span: *span,
                })
            }
            Stmt::Fallthrough(span) => {
                if self.match_depth == 0 {
                    return Err(err_code(
                        *span,
                        "'fallthrough' outside of a match",
                        "E3025",
                    ));
                }
                Ok(TypedStmt::Fallthrough(*span))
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

    fn push_label(&mut self, label: &Option<String>, is_loop: bool) {
        if let Some(name) = label {
            self.labels.push(LabelFrame {
                name: name.clone(),
                is_loop,
            });
        }
    }

    fn pop_label(&mut self, label: &Option<String>) {
        if label.is_some() {
            self.labels.pop();
        }
    }

    fn check_pattern(
        &mut self,
        pattern: &Pattern,
        subject_ty: &Type,
    ) -> Result<TypedPattern, SemaError> {
        match pattern {
            Pattern::Wildcard(_) => Ok(TypedPattern::Wildcard),
            Pattern::Nil(span) => {
                if !subject_ty.is_optional() {
                    return Err(err_code(
                        *span,
                        format!(
                            "the 'nil' pattern requires an optional subject, found '{}'",
                            subject_ty
                        ),
                        "E3026",
                    ));
                }
                Ok(TypedPattern::Nil)
            }
            Pattern::Tuple(patterns, span) => {
                let elements = match subject_ty {
                    Type::Tuple(elements) => elements.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "tuple patterns require a tuple subject, found '{}'",
                                other
                            ),
                            "E3026",
                        ))
                    }
                };
                if elements.len() != patterns.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "tuple pattern has {} elements but subject has {}",
                            patterns.len(),
                            elements.len()
                        ),
                        "E3026",
                    ));
                }
                let mut typed = Vec::new();
                for (pattern, ty) in patterns.iter().zip(elements.iter()) {
                    typed.push(self.check_pattern(pattern, ty)?);
                }
                Ok(TypedPattern::Tuple(typed))
            }
            Pattern::Expr(expr) => {
                if let Expr::Range {
                    start,
                    end,
                    inclusive,
                    span,
                } = expr
                {
                    if subject_ty != &Type::Int {
                        return Err(err_code(
                            *span,
                            format!(
                                "range patterns currently require an Int subject, found '{}'",
                                subject_ty
                            ),
                            "E3026",
                        ));
                    }
                    let start = self.check_expr_expected(start, Some(&Type::Int))?;
                    let start = self.coerce_expr(start, &Type::Int)?;
                    let end = self.check_expr_expected(end, Some(&Type::Int))?;
                    let end = self.coerce_expr(end, &Type::Int)?;
                    let typed = TypedExpr {
                        kind: TypedExprKind::Range {
                            start: Box::new(start),
                            end: Box::new(end),
                            inclusive: *inclusive,
                        },
                        ty: Type::Range(Box::new(Type::Int)),
                        span: *span,
                    };
                    return Ok(TypedPattern::Value(typed));
                }

                if !is_comparable(subject_ty) {
                    return Err(err_code(
                        expr.span(),
                        format!("cannot match values of type '{}'", subject_ty),
                        "E3026",
                    ));
                }
                let value = self.check_expr_expected(expr, Some(subject_ty))?;
                let value = self.coerce_expr(value, subject_ty)?;
                Ok(TypedPattern::Value(value))
            }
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
            Expr::Char(v, span) => Ok(typed(TypedExprKind::Char(*v), Type::Character, *span)),
            Expr::Bool(v, span) => Ok(typed(TypedExprKind::Bool(*v), Type::Bool, *span)),
            Expr::String(v, span) => Ok(typed(
                TypedExprKind::String(v.clone()),
                Type::String,
                *span,
            )),
            Expr::Interpolation(parts, span) => {
                let mut typed_parts = Vec::new();
                for part in parts {
                    match part {
                        InterpPart::Literal(text) => {
                            typed_parts.push(TypedInterpPart::Literal(text.clone()))
                        }
                        InterpPart::Expr(e) => {
                            let value = self.check_expr(e)?;
                            if !is_interpolatable(&value.ty) {
                                return Err(err_code(
                                    *span,
                                    format!(
                                        "cannot interpolate a value of type '{}'",
                                        value.ty
                                    ),
                                    "E3022",
                                ));
                            }
                            typed_parts.push(TypedInterpPart::Expr(value));
                        }
                    }
                }
                Ok(typed(
                    TypedExprKind::Interpolation(typed_parts),
                    Type::String,
                    *span,
                ))
            }
            Expr::Tuple(items, span) => {
                let expected_items = match expected {
                    Some(Type::Tuple(expected_items)) if expected_items.len() == items.len() => {
                        Some(expected_items)
                    }
                    _ => None,
                };
                let mut typed_items = Vec::new();
                let mut item_types = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    let expected_item = expected_items.map(|t| &t[i]);
                    let mut value = self.check_expr_expected(item, expected_item)?;
                    if let Some(e) = expected_item {
                        value = self.coerce_expr(value, e)?;
                    }
                    item_types.push(value.ty.clone());
                    typed_items.push(value);
                }
                if let Some(Type::Tuple(expected_items)) = expected {
                    if expected_items.len() != items.len() {
                        return Err(err_code(
                            *span,
                            format!(
                                "tuple arity mismatch: expected {}, found {}",
                                expected_items.len(),
                                items.len()
                            ),
                            "E3020",
                        ));
                    }
                }
                Ok(typed(
                    TypedExprKind::Tuple(typed_items),
                    Type::Tuple(item_types),
                    *span,
                ))
            }
            Expr::ArrayLiteral(items, span) => {
                let expected_elem = match expected {
                    Some(Type::Array(elem)) => Some(elem.as_ref()),
                    _ => None,
                };
                let mut typed_items = Vec::new();
                let mut elem_ty = expected_elem.cloned();
                for item in items {
                    let value = if let Some(e) = expected_elem {
                        let value = self.check_expr_expected(item, Some(e))?;
                        self.coerce_expr(value, e)?
                    } else {
                        self.check_expr(item)?
                    };
                    if elem_ty.is_none() {
                        elem_ty = Some(value.ty.clone());
                    }
                    typed_items.push(value);
                }
                let elem_ty = match elem_ty {
                    Some(t) => t,
                    None => {
                        return Err(err_code(
                            *span,
                            "cannot infer the element type of an empty list; add a type annotation",
                            "E3017",
                        ))
                    }
                };
                let mut final_items = Vec::new();
                for value in typed_items {
                    final_items.push(self.coerce_expr(value, &elem_ty)?);
                }
                Ok(typed(
                    TypedExprKind::ArrayLiteral(final_items),
                    Type::Array(Box::new(elem_ty)),
                    *span,
                ))
            }
            Expr::MapLiteral(entries, span) => {
                let (expected_key, expected_val) = match expected {
                    Some(Type::Dictionary(k, v)) => (Some(k.as_ref()), Some(v.as_ref())),
                    _ => (None, None),
                };
                let mut typed_entries = Vec::new();
                let mut key_ty = expected_key.cloned();
                let mut val_ty = expected_val.cloned();
                for (key, value) in entries {
                    let key = if let Some(k) = expected_key {
                        let key = self.check_expr_expected(key, Some(k))?;
                        self.coerce_expr(key, k)?
                    } else {
                        self.check_expr(key)?
                    };
                    let value = if let Some(v) = expected_val {
                        let value = self.check_expr_expected(value, Some(v))?;
                        self.coerce_expr(value, v)?
                    } else {
                        self.check_expr(value)?
                    };
                    if key_ty.is_none() {
                        key_ty = Some(key.ty.clone());
                    }
                    if val_ty.is_none() {
                        val_ty = Some(value.ty.clone());
                    }
                    typed_entries.push((key, value));
                }
                let (key_ty, val_ty) = match (key_ty, val_ty) {
                    (Some(k), Some(v)) => (k, v),
                    _ => {
                        return Err(err_code(
                            *span,
                            "cannot infer the type of an empty map; add a type annotation",
                            "E3017",
                        ))
                    }
                };
                let mut final_entries = Vec::new();
                for (key, value) in typed_entries {
                    let key = self.coerce_expr(key, &key_ty)?;
                    let value = self.coerce_expr(value, &val_ty)?;
                    final_entries.push((key, value));
                }
                Ok(typed(
                    TypedExprKind::MapLiteral(final_entries),
                    Type::Dictionary(Box::new(key_ty), Box::new(val_ty)),
                    *span,
                ))
            }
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
            Expr::TupleIndex { base, index, span } => {
                let base = self.check_expr(base)?;
                let items = match &base.ty {
                    Type::Tuple(items) => items.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("cannot access '.{}' on non-tuple type '{}'", index, other),
                            "E3020",
                        ))
                    }
                };
                let ty = items.get(*index).cloned().ok_or_else(|| {
                    err_code(
                        *span,
                        format!("tuple index {} is out of range for tuple with {} elements", index, items.len()),
                        "E3020",
                    )
                })?;
                Ok(TypedExpr {
                    kind: TypedExprKind::TupleIndex {
                        base: Box::new(base),
                        index: *index,
                    },
                    ty,
                    span: *span,
                })
            }
            Expr::Subscript { base, index, span } => {
                let base = self.check_expr(base)?;
                match &base.ty {
                    Type::Array(elem) => {
                        let elem = elem.as_ref().clone();
                        let index = self.check_expr_expected(index, Some(&Type::Int))?;
                        let index = self.coerce_expr(index, &Type::Int)?;
                        Ok(TypedExpr {
                            kind: TypedExprKind::Subscript {
                                base: Box::new(base),
                                index: Box::new(index),
                            },
                            ty: elem,
                            span: *span,
                        })
                    }
                    Type::Dictionary(key, value) => {
                        let key_ty = key.as_ref().clone();
                        let val_ty = value.as_ref().clone();
                        let index = self.check_expr_expected(index, Some(&key_ty))?;
                        let index = self.coerce_expr(index, &key_ty)?;
                        Ok(TypedExpr {
                            kind: TypedExprKind::Subscript {
                                base: Box::new(base),
                                index: Box::new(index),
                            },
                            ty: Type::Optional(Box::new(val_ty)),
                            span: *span,
                        })
                    }
                    other => Err(err_code(
                        *span,
                        format!("type '{}' does not support subscripting", other),
                        "E3021",
                    )),
                }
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
                    UnaryOp::Neg => {
                        if inner.ty.is_numeric() {
                            inner.ty.clone()
                        } else {
                            return Err(err_code(
                                *span,
                                format!("unary '-' requires a numeric type, found '{}'", inner.ty),
                                "E3003",
                            ));
                        }
                    }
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
                if let Some(target) = builtin_type(callee) {
                    return self.check_conversion(target, args, *span);
                }
                if callee == "count" {
                    if args.len() != 1 {
                        return Err(err_code(
                            *span,
                            format!("'count' expects 1 argument, got {}", args.len()),
                            "E3007",
                        ));
                    }
                    let value = self.check_expr(&args[0])?;
                    let supported = matches!(
                        value.ty,
                        Type::Array(_) | Type::Dictionary(_, _) | Type::String
                    );
                    if !supported {
                        return Err(err_code(
                            *span,
                            format!("'count' does not support type '{}'", value.ty),
                            "E3023",
                        ));
                    }
                    return Ok(typed(
                        TypedExprKind::Count(Box::new(value)),
                        Type::Int,
                        *span,
                    ));
                }
                if callee == "append" {
                    if args.len() != 2 {
                        return Err(err_code(
                            *span,
                            format!("'append' expects 2 arguments, got {}", args.len()),
                            "E3007",
                        ));
                    }
                    if let Expr::Ident(name, _) = &args[0] {
                        let sym = self.lookup(name).ok_or_else(|| {
                            err_code(*span, format!("undefined variable '{}'", name), "E3002")
                        })?;
                        if !sym.mutable {
                            return Err(err_code(
                                *span,
                                format!("cannot append to const '{}'", name),
                                "E3004",
                            ));
                        }
                    } else {
                        return Err(err_code(
                            *span,
                            "'append' target must be a mutable variable",
                            "E3024",
                        ));
                    }
                    let list = self.check_expr(&args[0])?;
                    let elem = match &list.ty {
                        Type::Array(elem) => elem.as_ref().clone(),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'append' requires a List, found '{}'", other),
                                "E3023",
                            ))
                        }
                    };
                    let value = self.check_expr_expected(&args[1], Some(&elem))?;
                    let value = self.coerce_expr(value, &elem)?;
                    return Ok(typed(
                        TypedExprKind::Append {
                            list: Box::new(list),
                            value: Box::new(value),
                        },
                        Type::Void,
                        *span,
                    ));
                }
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

    fn check_conversion(
        &mut self,
        target: Type,
        args: &[Expr],
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if args.len() != 1 {
            return Err(err_code(
                span,
                format!("'{}' conversion expects 1 argument, got {}", target, args.len()),
                "E3007",
            ));
        }
        let value = self.check_expr(&args[0])?;
        let value = self.convert_expr(value, &target, span)?;
        Ok(typed(
            TypedExprKind::Convert(Box::new(value)),
            target,
            span,
        ))
    }

    fn convert_expr(
        &self,
        value: TypedExpr,
        target: &Type,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if &value.ty == target {
            return Ok(value);
        }
        let allowed = (value.ty.is_numeric() && target.is_numeric())
            || (value.ty == Type::Character && target.is_integer())
            || (value.ty.is_integer() && target == &Type::Character)
            || (value.ty == Type::Character && target == &Type::String);
        if !allowed {
            return Err(err_code(
                span,
                format!("cannot convert '{}' to '{}'", value.ty, target),
                "E3018",
            ));
        }
        Ok(value)
    }

    fn unify_numeric(
        &self,
        left: &TypedExpr,
        right: &TypedExpr,
        span: Span,
    ) -> Result<Type, SemaError> {
        if !left.ty.is_numeric() || !right.ty.is_numeric() {
            return Err(err_code(
                span,
                format!(
                    "numeric operation requires numeric operands, found '{}' and '{}'",
                    left.ty, right.ty
                ),
                "E3003",
            ));
        }
        if left.ty == right.ty {
            return Ok(left.ty.clone());
        }
        if matches!(left.kind, TypedExprKind::Int(_)) {
            return Ok(right.ty.clone());
        }
        if matches!(right.kind, TypedExprKind::Int(_)) {
            return Ok(left.ty.clone());
        }
        if matches!(left.kind, TypedExprKind::Float(_)) && right.ty.is_float() {
            return Ok(right.ty.clone());
        }
        if matches!(right.kind, TypedExprKind::Float(_)) && left.ty.is_float() {
            return Ok(left.ty.clone());
        }
        Err(err_code(
            span,
            format!(
                "type mismatch: cannot mix '{}' and '{}' without an explicit conversion",
                left.ty, right.ty
            ),
            "E3003",
        ))
    }

    fn check_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        match op {
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Mod
            | BinaryOp::AddWrap
            | BinaryOp::SubWrap
            | BinaryOp::MulWrap => {
                if matches!(op, BinaryOp::Add) {
                    let l = self.check_expr(left)?;
                    let r = self.check_expr(right)?;
                    if l.ty == Type::String && r.ty == Type::String {
                        return Ok(TypedExpr {
                            kind: TypedExprKind::Binary {
                                op,
                                left: Box::new(l),
                                right: Box::new(r),
                            },
                            ty: Type::String,
                            span,
                        });
                    }
                }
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
                let common = if l.ty.is_numeric() && r.ty.is_numeric() {
                    self.unify_numeric(&l, &r, span)?
                } else {
                    common_type(&l.ty, &r.ty).ok_or_else(|| {
                        err_code(
                            span,
                            format!("cannot compare '{}' and '{}'", l.ty, r.ty),
                            "E3003",
                        )
                    })?
                };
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
        let ty = self.unify_numeric(&l, &r, span)?;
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
        // A negated integer literal is still a literal, so allow it to take
        // the expected numeric type (for example `Int8 = -128`).
        if let TypedExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } = &expr.kind
        {
            if let TypedExprKind::Int(v) = &inner.kind {
                let neg = -v;
                if expected.is_integer() {
                    if !int_literal_fits(neg, expected) {
                        return Err(err_code(
                            span,
                            format!(
                                "integer literal {} does not fit in type '{}'",
                                neg, expected
                            ),
                            "E3003",
                        ));
                    }
                    return Ok(typed(
                        TypedExprKind::Int(neg),
                        expected.clone(),
                        span,
                    ));
                }
                if expected.is_float() {
                    return Ok(typed(
                        TypedExprKind::Float(neg as f64),
                        expected.clone(),
                        span,
                    ));
                }
            }
        }
        // Numeric literals are polymorphic. Only literals can convert
        // implicitly; variables keep their declared type.
        match (expected, &expr.kind) {
            (target, TypedExprKind::Int(v)) if target.is_integer() => {
                if !int_literal_fits(*v, target) {
                    return Err(err_code(
                        span,
                        format!("integer literal {} does not fit in type '{}'", v, target),
                        "E3003",
                    ));
                }
                return Ok(typed(TypedExprKind::Int(*v), target.clone(), span));
            }
            (target, TypedExprKind::Int(v)) if target.is_float() => {
                return Ok(typed(
                    TypedExprKind::Float(*v as f64),
                    target.clone(),
                    span,
                ))
            }
            (target, TypedExprKind::Float(v)) if target.is_float() => {
                return Ok(typed(
                    TypedExprKind::Float(*v),
                    target.clone(),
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

    fn resolve_type(&self, ty: &Type, span: Span) -> Result<Type, SemaError> {
        self.resolve_type_depth(ty, span, 0)
    }

    fn resolve_type_depth(&self, ty: &Type, span: Span, depth: usize) -> Result<Type, SemaError> {
        if depth > 32 {
            return Err(err_code(
                span,
                "type alias cycle detected",
                "E3019",
            ));
        }
        match ty {
            Type::Named(name, args) => {
                let alias = self.aliases.get(name).ok_or_else(|| {
                    err_code(span, format!("unknown type '{}'", name), "E3019")
                })?;
                if !args.is_empty() {
                    return Err(err_code(
                        span,
                        format!("type alias '{}' does not take type arguments", name),
                        "E3019",
                    ));
                }
                self.resolve_type_depth(alias, span, depth + 1)
            }
            Type::Optional(inner) => Ok(Type::Optional(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Range(inner) => Ok(Type::Range(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Tuple(items) => Ok(Type::Tuple(
                items
                    .iter()
                    .map(|t| self.resolve_type_depth(t, span, depth))
                    .collect::<Result<_, _>>()?,
            )),
            Type::Array(inner) => Ok(Type::Array(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Dictionary(key, value) => Ok(Type::Dictionary(
                Box::new(self.resolve_type_depth(key, span, depth)?),
                Box::new(self.resolve_type_depth(value, span, depth)?),
            )),
            Type::Function(params, ret) => Ok(Type::Function(
                params
                    .iter()
                    .map(|t| self.resolve_type_depth(t, span, depth))
                    .collect::<Result<_, _>>()?,
                Box::new(self.resolve_type_depth(ret, span, depth)?),
            )),
            other => Ok(other.clone()),
        }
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
    if !a.is_numeric() || !b.is_numeric() {
        return None;
    }
    if a == b {
        return Some(a.clone());
    }
    if matches!(a, Type::Double) || matches!(b, Type::Double) {
        return Some(Type::Double);
    }
    if matches!(a, Type::Float) || matches!(b, Type::Float) {
        return Some(Type::Float);
    }
    None
}

fn is_comparable(ty: &Type) -> bool {
    match ty {
        Type::Bool | Type::String | Type::Character => true,
        Type::Optional(inner) => is_comparable(inner),
        other => other.is_numeric(),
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

fn is_printable(ty: &Type) -> bool {
    match ty {
        Type::Bool | Type::String | Type::Character => true,
        Type::Array(_) | Type::Dictionary(_, _) => true,
        Type::Tuple(items) => items.iter().all(is_printable),
        Type::Optional(inner) => is_printable(inner),
        other => other.is_numeric(),
    }
}

fn ensure_printable(ty: &Type, span: Span) -> Result<(), SemaError> {
    if is_printable(ty) {
        Ok(())
    } else {
        Err(err(span, format!("show() does not support type '{}'", ty)))
    }
}

fn is_interpolatable(ty: &Type) -> bool {
    is_printable(ty)
}

fn builtin_type(name: &str) -> Option<Type> {
    Some(match name {
        "Int" => Type::Int,
        "Int8" => Type::Int8,
        "Int16" => Type::Int16,
        "Int32" => Type::Int32,
        "Int64" => Type::Int64,
        "UInt" => Type::UInt,
        "UInt8" => Type::UInt8,
        "UInt16" => Type::UInt16,
        "UInt32" => Type::UInt32,
        "UInt64" => Type::UInt64,
        "Double" => Type::Double,
        "Float" => Type::Float,
        "Char" => Type::Character,
        "Bool" => Type::Bool,
        "String" => Type::String,
        _ => return None,
    })
}

fn int_literal_fits(value: i64, ty: &Type) -> bool {
    let Some((bits, signed)) = ty.integer_info() else {
        return false;
    };
    if signed {
        if bits >= 64 {
            true
        } else {
            let min = -(1i64 << (bits - 1));
            let max = (1i64 << (bits - 1)) - 1;
            value >= min && value <= max
        }
    } else if bits >= 64 {
        value >= 0
    } else {
        value >= 0 && (value as u64) < (1u64 << bits)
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
        Some(Stmt::Match { arms, .. }) => arms.iter().all(|arm| block_always_returns(&arm.body)),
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

fn block_contains_fallthrough(block: &TypedBlock) -> bool {
    block.statements.iter().any(stmt_contains_fallthrough)
}

fn stmt_contains_fallthrough(stmt: &TypedStmt) -> bool {
    match stmt {
        TypedStmt::Fallthrough(_) => true,
        TypedStmt::If {
            then_block,
            else_block,
            ..
        } => {
            block_contains_fallthrough(then_block)
                || else_block
                    .as_ref()
                    .map(block_contains_fallthrough)
                    .unwrap_or(false)
        }
        TypedStmt::IfLet {
            then_block,
            else_block,
            ..
        } => {
            block_contains_fallthrough(then_block)
                || else_block
                    .as_ref()
                    .map(block_contains_fallthrough)
                    .unwrap_or(false)
        }
        TypedStmt::While { body, .. }
        | TypedStmt::RepeatWhile { body, .. }
        | TypedStmt::ForIn { body, .. } => block_contains_fallthrough(body),
        // A nested match binds its own `fallthrough`; it cannot escape to
        // the enclosing match arm.
        TypedStmt::Match { .. } => false,
        _ => false,
    }
}

fn match_is_exhaustive(ty: &Type, arms: &[TypedMatchArm]) -> bool {
    if arms.iter().any(|arm| arm.is_default) {
        return true;
    }
    if arms.iter().any(|arm| {
        !arm.is_default
            && arm
                .patterns
                .iter()
                .any(|pattern| matches!(pattern, TypedPattern::Wildcard))
    }) {
        return true;
    }
    if ty == &Type::Bool {
        let mut saw_true = false;
        let mut saw_false = false;
        for arm in arms {
            for pattern in &arm.patterns {
                if let TypedPattern::Value(expr) = pattern {
                    if let TypedExprKind::Bool(value) = expr.kind {
                        if value {
                            saw_true = true;
                        } else {
                            saw_false = true;
                        }
                    }
                }
            }
        }
        return saw_true && saw_false;
    }
    false
}

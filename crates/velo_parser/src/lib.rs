use thiserror::Error;
use velo_ast::*;
use velo_lexer::{Token, TokenKind};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[line {line}, col {col}] {message}")]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    pub fn parse_program(mut self) -> Result<Program, ParseError> {
        let mut functions = Vec::new();
        while !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            if self.check(&TokenKind::Ident) && self.peek().lexeme == "fn" {
                return Err(self.err_here("use 'function' instead of 'fn'"));
            }
            functions.push(self.parse_function()?);
        }
        Ok(Program { functions })
    }

    fn parse_function(&mut self) -> Result<Function, ParseError> {
        let fn_tok = self.consume(&TokenKind::Function, "expected 'function'")?;
        let name_tok = self.consume_ident("expected function name")?;
        self.consume(&TokenKind::LParen, "expected '(' after function name")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RParen) {
            loop {
                let p_name = self.consume_ident("expected parameter name")?;
                self.consume(&TokenKind::Colon, "expected ':' after parameter name")?;
                let ty = self.parse_type()?;
                params.push(Param { name: p_name.lexeme.clone(), ty, span: span_of(&p_name) });
                if !self.match_kind(&TokenKind::Comma) { break; }
            }
        }
        self.consume(&TokenKind::RParen, "expected ')' after parameters")?;
        let return_type = if self.match_kind(&TokenKind::FatArrow) {
            self.parse_type()?
        } else {
            Type::Void
        };
        let body = self.parse_block()?;
        Ok(Function { name: name_tok.lexeme.clone(), params, return_type, body, span: span_of(&fn_tok) })
    }

    fn parse_type(&mut self) -> Result<Type, ParseError> {
        let tok = self.advance().clone();
        match tok.kind {
            TokenKind::IntegerType => Ok(Type::Int),
            TokenKind::BooleanType => Ok(Type::Bool),
            TokenKind::TextType => Ok(Type::String),
            TokenKind::Ident if tok.lexeme == "Int" => {
                Err(self.err_at(&tok, "use 'Integer' instead of 'Int'"))
            }
            TokenKind::Ident if tok.lexeme == "Bool" => {
                Err(self.err_at(&tok, "use 'Boolean' instead of 'Bool'"))
            }
            TokenKind::Ident if tok.lexeme == "String" => {
                Err(self.err_at(&tok, "use 'Text' instead of 'String'"))
            }
            _ => Err(self.err_at(&tok, "expected type (Integer, Boolean, or Text)")),
        }
    }

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let brace = self.consume(&TokenKind::LBrace, "expected '{'")?;
        let mut statements = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.match_kind(&TokenKind::Semicolon) {
                continue;
            }
            statements.push(self.parse_statement()?);
        }
        self.consume(&TokenKind::RBrace, "expected '}'")?;
        Ok(Block { statements, span: span_of(&brace) })
    }

    fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        if self.check(&TokenKind::Ident) && self.check_next(&TokenKind::Ident) {
            let hint = match self.peek().lexeme.as_str() {
                "var" => Some("use 'mutable' instead of 'var'"),
                "const" => Some("use 'constant' instead of 'const'"),
                _ => None,
            };
            if let Some(hint) = hint {
                return Err(self.err_here(hint));
            }
        }
        if self.check(&TokenKind::Mutable) { return self.parse_var_decl(); }
        if self.check(&TokenKind::Constant) { return self.parse_const_decl(); }
        if self.check(&TokenKind::If) { return self.parse_if(); }
        if self.check(&TokenKind::While) { return self.parse_while(); }
        if self.check(&TokenKind::Show) { return self.parse_show(); }
        if self.check(&TokenKind::Return) { return self.parse_return(); }

        // assignment or expression statement
        if self.check(&TokenKind::Ident) && self.check_next(&TokenKind::Eq) {
            let name = self.consume_ident("expected identifier")?;
            self.consume(&TokenKind::Eq, "expected '='")?;
            let value = self.parse_expression()?;
            self.consume(&TokenKind::Semicolon, "expected ';' after assignment")?;
            return Ok(Stmt::Assign { name: name.lexeme.clone(), value, span: span_of(&name) });
        }

        let expr = self.parse_expression()?;
        if let Expr::Call { .. } = &expr {
            self.consume(&TokenKind::Semicolon, "expected ';' after expression statement")?;
            Ok(Stmt::Expr(expr))
        } else {
            Err(ParseError { message: "expression statements are not supported; only function calls are allowed".into(), line: expr.span().line, col: expr.span().col })
        }
    }

    fn parse_var_decl(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Mutable, "expected 'mutable'")?;
        let name = self.consume_ident("expected mutable variable name")?;
        self.consume(&TokenKind::Colon, "expected ':' after variable name")?;
        let ty = self.parse_type()?;
        self.consume(&TokenKind::Eq, "expected '=' in mutable declaration")?;
        let init = self.parse_expression()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after mutable declaration")?;
        Ok(Stmt::VarDecl { name: name.lexeme.clone(), ty, init, span: span_of(&kw) })
    }

    fn parse_const_decl(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Constant, "expected 'constant'")?;
        let name = self.consume_ident("expected constant name")?;
        self.consume(&TokenKind::Colon, "expected ':' after constant name")?;
        let ty = self.parse_type()?;
        self.consume(&TokenKind::Eq, "expected '=' in constant declaration")?;
        let init = self.parse_expression()?;
        self.consume(&TokenKind::Semicolon, "expected ';' after constant declaration")?;
        Ok(Stmt::ConstDecl { name: name.lexeme.clone(), ty, init, span: span_of(&kw) })
    }

    fn parse_if(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::If, "expected 'if'")?;
        let cond = self.parse_expression()?;
        let then_block = self.parse_block()?;
        let else_block = if self.match_kind(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                let if_stmt = self.parse_if()?;
                let span = if let Stmt::If { span, .. } = &if_stmt { *span } else { span_of(&kw) };
                Some(Block { statements: vec![if_stmt], span })
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };
        Ok(Stmt::If { cond, then_block, else_block, span: span_of(&kw) })
    }

    fn parse_while(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::While, "expected 'while'")?;
        let cond = self.parse_expression()?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body, span: span_of(&kw) })
    }

    fn parse_show(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Show, "expected 'show'")?;
        self.consume(&TokenKind::LParen, "expected '(' after 'show'")?;
        let value = self.parse_expression()?;
        self.consume(&TokenKind::RParen, "expected ')' after show argument")?;
        self.consume(&TokenKind::Semicolon, "expected ';' after show statement")?;
        Ok(Stmt::Show { value, span: span_of(&kw) })
    }

    fn parse_return(&mut self) -> Result<Stmt, ParseError> {
        let kw = self.consume(&TokenKind::Return, "expected 'return'")?;
        let value = if self.check(&TokenKind::Semicolon)
            || self.check(&TokenKind::RBrace)
            || self.check(&TokenKind::Eof)
        {
            None
        } else if self.can_start_expr() {
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.consume(&TokenKind::Semicolon, "expected ';' after return statement")?;
        Ok(Stmt::Return { value, span: span_of(&kw) })
    }

    fn parse_expression(&mut self) -> Result<Expr, ParseError> { self.parse_equality() }

    fn parse_equality(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_comparison()?;
        while let Some(op) = self.match_binary(&[TokenKind::EqEq, TokenKind::BangEq]) {
            let right = self.parse_comparison()?;
            let span = expr.span();
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right), span };
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_term()?;
        while let Some(op) = self.match_binary(&[TokenKind::Lt, TokenKind::Lte, TokenKind::Gt, TokenKind::Gte]) {
            let right = self.parse_term()?;
            let span = expr.span();
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right), span };
        }
        Ok(expr)
    }

    fn parse_term(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_factor()?;
        while let Some(op) = self.match_binary(&[TokenKind::Plus, TokenKind::Minus]) {
            let right = self.parse_factor()?;
            let span = expr.span();
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right), span };
        }
        Ok(expr)
    }

    fn parse_factor(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_unary()?;
        while let Some(op) = self.match_binary(&[TokenKind::Star, TokenKind::Slash, TokenKind::Percent]) {
            let right = self.parse_unary()?;
            let span = expr.span();
            expr = Expr::Binary { op, left: Box::new(expr), right: Box::new(right), span };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        if self.match_kind(&TokenKind::Bang) {
            let op_tok = self.previous().clone();
            let expr = self.parse_unary()?;
            let span = span_of(&op_tok);
            return Ok(Expr::Unary { op: UnaryOp::Not, expr: Box::new(expr), span });
        }
        if self.match_kind(&TokenKind::Minus) {
            let op_tok = self.previous().clone();
            let expr = self.parse_unary()?;
            let span = span_of(&op_tok);
            return Ok(Expr::Unary { op: UnaryOp::Neg, expr: Box::new(expr), span });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let tok = self.advance().clone();
        match tok.kind {
            TokenKind::Int => {
                let val: i64 = tok.lexeme.parse().map_err(|e: std::num::ParseIntError| match e.kind() {
                    std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow => {
                        self.err_at(&tok, "integer literal out of range for Integer")
                    }
                    _ => self.err_at(&tok, "invalid integer literal"),
                })?;
                Ok(Expr::Int(val, span_of(&tok)))
            }
            TokenKind::True => Ok(Expr::Bool(true, span_of(&tok))),
            TokenKind::False => Ok(Expr::Bool(false, span_of(&tok))),
            TokenKind::String => Ok(Expr::String(tok.lexeme.clone(), span_of(&tok))),
            TokenKind::Ident => {
                if self.check(&TokenKind::LParen) {
                    self.consume(&TokenKind::LParen, "expected '('")?;
                    let mut args = Vec::new();
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expression()?);
                            if !self.match_kind(&TokenKind::Comma) { break; }
                        }
                    }
                    self.consume(&TokenKind::RParen, "expected ')' after arguments")?;
                    Ok(Expr::Call { callee: tok.lexeme.clone(), args, span: span_of(&tok) })
                } else {
                    Ok(Expr::Ident(tok.lexeme.clone(), span_of(&tok)))
                }
            }
            TokenKind::LParen => {
                let expr = self.parse_expression()?;
                self.consume(&TokenKind::RParen, "expected ')' after expression")?;
                Ok(Expr::Group(Box::new(expr), span_of(&tok)))
            }
            _ => Err(self.err_at(&tok, "expected expression")),
        }
    }

    fn match_binary(&mut self, kinds: &[TokenKind]) -> Option<BinaryOp> {
        for k in kinds {
            if self.check(k) {
                let tok = self.advance().clone();
                return Some(match tok.kind {
                    TokenKind::Plus => BinaryOp::Add,
                    TokenKind::Minus => BinaryOp::Sub,
                    TokenKind::Star => BinaryOp::Mul,
                    TokenKind::Slash => BinaryOp::Div,
                    TokenKind::Percent => BinaryOp::Mod,
                    TokenKind::EqEq => BinaryOp::Eq,
                    TokenKind::BangEq => BinaryOp::Neq,
                    TokenKind::Lt => BinaryOp::Lt,
                    TokenKind::Lte => BinaryOp::Lte,
                    TokenKind::Gt => BinaryOp::Gt,
                    TokenKind::Gte => BinaryOp::Gte,
                    _ => return None,
                });
            }
        }
        None
    }

    fn can_start_expr(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Int | TokenKind::True | TokenKind::False | TokenKind::String |
            TokenKind::Ident | TokenKind::LParen | TokenKind::Bang | TokenKind::Minus
        )
    }

    fn consume(&mut self, kind: &TokenKind, msg: &str) -> Result<Token, ParseError> {
        if self.check(kind) { Ok(self.advance().clone()) } else { Err(self.err_here(msg)) }
    }

    fn consume_ident(&mut self, msg: &str) -> Result<Token, ParseError> {
        if self.check(&TokenKind::Ident) { Ok(self.advance().clone()) } else { Err(self.err_here(msg)) }
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) { self.advance(); true } else { false }
    }

    fn check(&self, kind: &TokenKind) -> bool { &self.peek().kind == kind }
    fn check_next(&self, kind: &TokenKind) -> bool { self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(kind) }
    fn advance(&mut self) -> &Token { if !self.is_at_end() { self.pos += 1; } self.previous() }
    fn is_at_end(&self) -> bool { self.peek().kind == TokenKind::Eof }
    fn peek(&self) -> &Token { &self.tokens[self.pos] }
    fn previous(&self) -> &Token { &self.tokens[self.pos - 1] }

    fn err_here(&self, msg: &str) -> ParseError { self.err_at(self.peek(), msg) }
    fn err_at(&self, tok: &Token, msg: &str) -> ParseError {
        ParseError { message: msg.into(), line: tok.line, col: tok.col }
    }
}

fn span_of(tok: &Token) -> Span {
    Span::new(tok.start, tok.end, tok.line, tok.col)
}

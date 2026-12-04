use std::fmt;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub line: usize,
    pub col: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // keywords
    Var,
    Const,
    Fn,
    If,
    Else,
    While,
    For,
    In,
    Break,
    Continue,
    Return,
    Show,
    True,
    False,
    Nil,
    IntType,
    DoubleType,
    FloatType,
    BoolType,
    StringType,

    // literals / identifiers
    Ident,
    Int,
    Float,
    String,

    // symbols
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semicolon,
    FatArrow,
    Eq,
    EqEq,
    BangEq,
    Lt,
    Lte,
    Gt,
    Gte,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Question,
    QuestionQuestion,
    DotDotLt,
    DotDotDot,

    Eof,
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[line {line}, col {col}] {message}")]
pub struct LexError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

pub struct Lexer<'a> {
    src: &'a [u8],
    i: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Self { src: input.as_bytes(), i: 0, line: 1, col: 1 }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            let tok = self.next_token()?;
            let is_eof = tok.kind == TokenKind::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }

    fn next_token(&mut self) -> Result<Token, LexError> {
        self.skip_ws_and_comments()?;
        let line = self.line;
        let col = self.col;
        let start = self.i;
        if self.is_at_end() {
            return Ok(self.make_token(TokenKind::Eof, "", line, col, start, start));
        }
        let c = self.advance();
        let kind = match c {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semicolon,
            b'+' => TokenKind::Plus,
            b'*' => TokenKind::Star,
            b'%' => TokenKind::Percent,
            b'-' => {
                if self.match_byte(b'>') {
                    return Err(LexError {
                        message: "use '=>' instead of '->' for return types".into(),
                        line,
                        col,
                    });
                }
                TokenKind::Minus
            }
            b'=' => {
                if self.match_byte(b'=') {
                    TokenKind::EqEq
                } else if self.match_byte(b'>') {
                    TokenKind::FatArrow
                } else {
                    TokenKind::Eq
                }
            }
            b'!' => {
                if self.match_byte(b'=') { TokenKind::BangEq } else { TokenKind::Bang }
            }
            b'?' => {
                if self.match_byte(b'?') { TokenKind::QuestionQuestion } else { TokenKind::Question }
            }
            b'.' => {
                if self.match_byte(b'.') {
                    if self.match_byte(b'<') {
                        TokenKind::DotDotLt
                    } else if self.match_byte(b'.') {
                        TokenKind::DotDotDot
                    } else {
                        return Err(LexError {
                            message: "expected '..<' or '...' after '..'".into(),
                            line,
                            col,
                        });
                    }
                } else {
                    return Err(LexError {
                        message: "unexpected '.'; use '..<' or '...' for ranges".into(),
                        line,
                        col,
                    });
                }
            }
            b'<' => {
                if self.match_byte(b'=') { TokenKind::Lte } else { TokenKind::Lt }
            }
            b'>' => {
                if self.match_byte(b'=') { TokenKind::Gte } else { TokenKind::Gt }
            }
            b'/' => TokenKind::Slash,
            b'"' => return self.string(line, col, start),
            c if c.is_ascii_digit() => return self.number(line, col, start),
            c if is_ident_start(c) => return self.ident(line, col, start),
            _ => {
                return Err(LexError {
                    message: format!("unexpected character '{}'", c as char),
                    line,
                    col,
                });
            }
        };
        let end = self.i;
        let lexeme = self.slice(start, end);
        Ok(self.make_token(kind, &lexeme, line, col, start, end))
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), LexError> {
        loop {
            while let Some(&c) = self.peek() {
                if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
                    self.advance();
                } else {
                    break;
                }
            }
            if self.peek() == Some(&b'/') && self.peek_next() == Some(&b'/') {
                while let Some(&c) = self.peek() {
                    if c == b'\n' { break; }
                    self.advance();
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn string(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        // Keep the literal as bytes so non-ASCII UTF-8 content is preserved.
        let mut value = Vec::new();
        while let Some(&c) = self.peek() {
            if c == b'"' {
                break;
            }
            if c == b'\n' {
                return Err(LexError { message: "unterminated string literal".into(), line, col });
            }
            let ch = self.advance();
            if ch == b'\\' {
                let esc = self.peek().copied().ok_or_else(|| LexError {
                    message: "unterminated escape sequence".into(),
                    line: self.line,
                    col: self.col,
                })?;
                self.advance();
                match esc {
                    b'n' => value.push(b'\n'),
                    b't' => value.push(b'\t'),
                    b'"' => value.push(b'"'),
                    b'\\' => value.push(b'\\'),
                    _ => {
                        return Err(LexError {
                            message: format!("invalid escape '\\{}'", esc as char),
                            line: self.line,
                            col: self.col.saturating_sub(1),
                        });
                    }
                }
            } else {
                value.push(ch);
            }
        }
        if self.peek() != Some(&b'"') {
            return Err(LexError { message: "unterminated string literal".into(), line, col });
        }
        self.advance(); // closing quote
        let end = self.i;
        let value = String::from_utf8(value).map_err(|_| LexError {
            message: "string literal is not valid UTF-8".into(),
            line,
            col,
        })?;
        Ok(Token {
            kind: TokenKind::String,
            lexeme: value,
            line,
            col,
            start,
            end,
        })
    }

    fn number(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        while let Some(&c) = self.peek() {
            if c.is_ascii_digit() { self.advance(); } else { break; }
        }
        let mut kind = TokenKind::Int;
        // A '.' is part of a float literal only when a digit follows it, so
        // future range operators such as '1...5' stay unambiguous.
        if self.peek() == Some(&b'.')
            && self.peek_next().map(|c| c.is_ascii_digit()).unwrap_or(false)
        {
            kind = TokenKind::Float;
            self.advance();
            while let Some(&c) = self.peek() {
                if c.is_ascii_digit() { self.advance(); } else { break; }
            }
        }
        let end = self.i;
        let lexeme = self.slice(start, end);
        Ok(self.make_token(kind, &lexeme, line, col, start, end))
    }

    fn ident(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        while let Some(&c) = self.peek() {
            if is_ident_continue(c) { self.advance(); } else { break; }
        }
        let end = self.i;
        let lexeme = self.slice(start, end);
        let kind = match lexeme.as_str() {
            "var" => TokenKind::Var,
            "const" => TokenKind::Const,
            "fn" => TokenKind::Fn,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "return" => TokenKind::Return,
            "show" => TokenKind::Show,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
            "Int" => TokenKind::IntType,
            "Double" => TokenKind::DoubleType,
            "Float" => TokenKind::FloatType,
            "Bool" => TokenKind::BoolType,
            "String" => TokenKind::StringType,
            _ => TokenKind::Ident,
        };
        Ok(self.make_token(kind, &lexeme, line, col, start, end))
    }

    fn make_token(&self, kind: TokenKind, lexeme: &str, line: usize, col: usize, start: usize, end: usize) -> Token {
        Token { kind, lexeme: lexeme.to_string(), line, col, start, end }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        String::from_utf8_lossy(&self.src[start..end]).to_string()
    }

    fn is_at_end(&self) -> bool { self.i >= self.src.len() }
    fn peek(&self) -> Option<&u8> { self.src.get(self.i) }
    fn peek_next(&self) -> Option<&u8> { self.src.get(self.i + 1) }

    fn advance(&mut self) -> u8 {
        let c = self.src[self.i];
        self.i += 1;
        if c == b'\n' { self.line += 1; self.col = 1; } else { self.col += 1; }
        c
    }

    fn match_byte(&mut self, expected: u8) -> bool {
        if self.peek() == Some(&expected) {
            self.advance();
            true
        } else {
            false
        }
    }
}

fn is_ident_start(c: u8) -> bool { c.is_ascii_alphabetic() || c == b'_' }
fn is_ident_continue(c: u8) -> bool { c.is_ascii_alphanumeric() || c == b'_' }

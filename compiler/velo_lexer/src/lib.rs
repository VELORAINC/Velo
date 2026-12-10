use std::fmt;
use thiserror::Error;

/// A decoded piece of a string literal. Interpolated expressions are kept as
/// raw source and parsed by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringSegment {
    Literal(String),
    Interp(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub lexeme: String,
    pub line: usize,
    pub col: usize,
    pub start: usize,
    pub end: usize,
    pub segments: Vec<StringSegment>,
}

impl Token {
    pub fn span(&self) -> velo_span::Span {
        velo_span::Span::new(self.start, self.end, self.line, self.col)
    }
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
    Repeat,
    For,
    In,
    Inout,
    Match,
    When,
    Default,
    Fallthrough,
    Break,
    Continue,
    Return,
    Show,
    Alias,
    Import,
    Module,
    Public,
    Private,
    Struct,
    Enum,
    Class,
    Case,
    Init,
    Deinit,
    SelfKw,
    Super,
    Mutating,
    Override,
    Weak,
    Unowned,
    Subscript,
    As,
    Is,
    Protocol,
    Extension,
    AssociatedType,
    TypeAlias,
    Extern,
    PtrType,
    At,
    Underscore,
    True,
    False,
    Nil,
    IntType,
    Int8Type,
    Int16Type,
    Int32Type,
    Int64Type,
    UIntType,
    UInt8Type,
    UInt16Type,
    UInt32Type,
    UInt64Type,
    ListType,
    MapType,
    CharType,
    DoubleType,
    FloatType,
    BoolType,
    StringType,
    VoidType,

    // literals / identifiers
    Ident,
    Int,
    Float,
    Char,
    String,
    InterpolatedString,

    // symbols
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semicolon,
    Dot,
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
    Amp,
    AmpAmp,
    PipePipe,
    PlusPercent,
    MinusPercent,
    StarPercent,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    Bang,
    Question,
    QuestionQuestion,
    QuestionDot,
    DotDotLt,
    DotDotDot,

    Comment,
    Whitespace,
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
    with_trivia: bool,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            src: input.as_bytes(),
            i: 0,
            line: 1,
            col: 1,
            with_trivia: false,
        }
    }

    pub fn with_trivia(mut self, enabled: bool) -> Self {
        self.with_trivia = enabled;
        self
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
        if self.with_trivia {
            let line = self.line;
            let col = self.col;
            let start = self.i;
            if self.is_at_end() {
                return Ok(self.make_token(TokenKind::Eof, "", line, col, start, start));
            }
            if self.peek() == Some(&b'/') && self.peek_next() == Some(&b'/') {
                while let Some(&c) = self.peek() {
                    if c == b'\n' {
                        break;
                    }
                    self.advance();
                }
                let end = self.i;
                return Ok(self.make_token(
                    TokenKind::Comment,
                    &self.slice(start, end),
                    line,
                    col,
                    start,
                    end,
                ));
            }
            if matches!(
                self.peek(),
                Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')
            ) {
                while let Some(&c) = self.peek() {
                    if c == b' ' || c == b'\t' || c == b'\r' || c == b'\n' {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let end = self.i;
                return Ok(self.make_token(
                    TokenKind::Whitespace,
                    &self.slice(start, end),
                    line,
                    col,
                    start,
                    end,
                ));
            }
        }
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
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b',' => TokenKind::Comma,
            b':' => TokenKind::Colon,
            b';' => TokenKind::Semicolon,
            b'+' => {
                if self.match_byte(b'%') {
                    TokenKind::PlusPercent
                } else if self.match_byte(b'=') {
                    TokenKind::PlusEq
                } else {
                    TokenKind::Plus
                }
            }
            b'*' => {
                if self.match_byte(b'%') {
                    TokenKind::StarPercent
                } else if self.match_byte(b'=') {
                    TokenKind::StarEq
                } else {
                    TokenKind::Star
                }
            }
            b'%' => {
                if self.match_byte(b'=') {
                    TokenKind::PercentEq
                } else {
                    TokenKind::Percent
                }
            }
            b'@' => TokenKind::At,
            b'&' => {
                if self.match_byte(b'&') {
                    TokenKind::AmpAmp
                } else {
                    TokenKind::Amp
                }
            }
            b'|' => {
                if self.match_byte(b'|') {
                    TokenKind::PipePipe
                } else {
                    return Err(LexError {
                        message: "unexpected character '|'".into(),
                        line,
                        col,
                    });
                }
            }
            b'-' => {
                if self.match_byte(b'%') {
                    TokenKind::MinusPercent
                } else if self.match_byte(b'=') {
                    TokenKind::MinusEq
                } else if self.match_byte(b'>') {
                    return Err(LexError {
                        message: "use '=>' instead of '->' for return types".into(),
                        line,
                        col,
                    });
                } else {
                    TokenKind::Minus
                }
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
                if self.match_byte(b'=') {
                    TokenKind::BangEq
                } else {
                    TokenKind::Bang
                }
            }
            b'?' => {
                if self.match_byte(b'?') {
                    TokenKind::QuestionQuestion
                } else if self.match_byte(b'.') {
                    TokenKind::QuestionDot
                } else {
                    TokenKind::Question
                }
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
                    TokenKind::Dot
                }
            }
            b'<' => {
                if self.match_byte(b'=') {
                    TokenKind::Lte
                } else {
                    TokenKind::Lt
                }
            }
            b'>' => {
                if self.match_byte(b'=') {
                    TokenKind::Gte
                } else {
                    TokenKind::Gt
                }
            }
            b'/' => {
                if self.match_byte(b'=') {
                    TokenKind::SlashEq
                } else {
                    TokenKind::Slash
                }
            }
            b'"' => return self.string(line, col, start),
            b'\'' => return self.char_literal(line, col, start),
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
                    if c == b'\n' {
                        break;
                    }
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
        let mut literal = Vec::new();
        let mut segments = Vec::new();
        let mut has_interp = false;
        while let Some(&c) = self.peek() {
            if c == b'"' {
                break;
            }
            if c == b'\n' {
                return Err(LexError {
                    message: "unterminated string literal".into(),
                    line,
                    col,
                });
            }
            if c == b'\\' {
                self.advance();
                let esc = self.peek().copied().ok_or_else(|| LexError {
                    message: "unterminated escape sequence".into(),
                    line: self.line,
                    col: self.col,
                })?;
                self.advance();
                match esc {
                    b'n' => literal.push(b'\n'),
                    b't' => literal.push(b'\t'),
                    b'r' => literal.push(b'\r'),
                    b'0' => literal.push(b'\0'),
                    b'"' => literal.push(b'"'),
                    b'\'' => literal.push(b'\''),
                    b'\\' => literal.push(b'\\'),
                    b'u' => {
                        let ch = self.unicode_escape(line, col)?;
                        let mut buf = [0u8; 4];
                        literal.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    _ => {
                        return Err(LexError {
                            message: format!("invalid escape '\\{}'", esc as char),
                            line: self.line,
                            col: self.col.saturating_sub(1),
                        });
                    }
                }
            } else if c == b'{' {
                if self.peek_next() == Some(&b'{') {
                    self.advance();
                    self.advance();
                    literal.push(b'{');
                } else {
                    self.advance();
                    has_interp = true;
                    if !literal.is_empty() {
                        let text = String::from_utf8(literal.clone()).map_err(|_| LexError {
                            message: "string literal is not valid UTF-8".into(),
                            line,
                            col,
                        })?;
                        segments.push(StringSegment::Literal(text));
                        literal.clear();
                    }
                    let expr = self.interp_expr(line, col)?;
                    segments.push(StringSegment::Interp(expr));
                }
            } else if c == b'}' {
                if self.peek_next() == Some(&b'}') {
                    self.advance();
                    self.advance();
                } else {
                    self.advance();
                }
                literal.push(b'}');
            } else {
                let ch = self.advance();
                literal.push(ch);
            }
        }
        if self.peek() != Some(&b'"') {
            return Err(LexError {
                message: "unterminated string literal".into(),
                line,
                col,
            });
        }
        self.advance(); // closing quote
        let end = self.i;

        if has_interp {
            if !literal.is_empty() {
                let text = String::from_utf8(literal).map_err(|_| LexError {
                    message: "string literal is not valid UTF-8".into(),
                    line,
                    col,
                })?;
                segments.push(StringSegment::Literal(text));
            }
            return Ok(Token {
                kind: TokenKind::InterpolatedString,
                lexeme: String::new(),
                line,
                col,
                start,
                end,
                segments,
            });
        }

        let value = String::from_utf8(literal).map_err(|_| LexError {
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
            segments: Vec::new(),
        })
    }

    /// Capture the source of an interpolation expression, starting just after
    /// the opening `{`. Nested braces and quoted text are skipped so a string
    /// inside the expression does not end the interpolation early.
    fn interp_expr(&mut self, line: usize, col: usize) -> Result<String, LexError> {
        let mut buf = Vec::new();
        let mut depth = 1usize;
        while let Some(&c) = self.peek() {
            if c == b'"' || c == b'\'' {
                let quote = c;
                self.advance();
                buf.push(quote);
                while let Some(&s) = self.peek() {
                    self.advance();
                    buf.push(s);
                    if s == b'\\' {
                        if let Some(&e) = self.peek() {
                            self.advance();
                            buf.push(e);
                        }
                    } else if s == quote {
                        break;
                    }
                }
                continue;
            }
            if c == b'{' {
                depth += 1;
                self.advance();
                buf.push(c);
                continue;
            }
            if c == b'}' {
                depth -= 1;
                self.advance();
                if depth == 0 {
                    break;
                }
                buf.push(c);
                continue;
            }
            self.advance();
            buf.push(c);
        }
        if depth != 0 {
            return Err(LexError {
                message: "unterminated string interpolation".into(),
                line,
                col,
            });
        }
        let src = String::from_utf8(buf).map_err(|_| LexError {
            message: "string interpolation is not valid UTF-8".into(),
            line,
            col,
        })?;
        let trimmed = src.trim();
        if trimmed.is_empty() {
            return Err(LexError {
                message: "empty string interpolation".into(),
                line,
                col,
            });
        }
        Ok(trimmed.to_string())
    }

    fn char_literal(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        let mut value = Vec::new();
        while let Some(&c) = self.peek() {
            if c == b'\'' {
                break;
            }
            if c == b'\n' {
                return Err(LexError {
                    message: "unterminated character literal".into(),
                    line,
                    col,
                });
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
                    b'r' => value.push(b'\r'),
                    b'0' => value.push(b'\0'),
                    b'\'' => value.push(b'\''),
                    b'"' => value.push(b'"'),
                    b'\\' => value.push(b'\\'),
                    b'u' => {
                        let ch = self.unicode_escape(line, col)?;
                        let mut buf = [0u8; 4];
                        value.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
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
        if self.peek() != Some(&b'\'') {
            return Err(LexError {
                message: "unterminated character literal".into(),
                line,
                col,
            });
        }
        self.advance();
        let end = self.i;
        let text = String::from_utf8(value).map_err(|_| LexError {
            message: "character literal is not valid UTF-8".into(),
            line,
            col,
        })?;
        let mut chars = text.chars();
        let ch = chars.next().ok_or_else(|| LexError {
            message: "empty character literal".into(),
            line,
            col,
        })?;
        if chars.next().is_some() {
            return Err(LexError {
                message: "character literal must contain exactly one character".into(),
                line,
                col,
            });
        }
        Ok(Token {
            kind: TokenKind::Char,
            lexeme: ch.to_string(),
            line,
            col,
            start,
            end,
            segments: Vec::new(),
        })
    }

    fn unicode_escape(&mut self, line: usize, col: usize) -> Result<char, LexError> {
        if self.peek() != Some(&b'{') {
            return Err(LexError {
                message: "expected '{' after '\\u'".into(),
                line,
                col,
            });
        }
        self.advance();
        let mut hex = String::new();
        while let Some(&c) = self.peek() {
            if c == b'}' {
                break;
            }
            if !c.is_ascii_hexdigit() {
                return Err(LexError {
                    message: "invalid unicode escape".into(),
                    line,
                    col,
                });
            }
            hex.push(c as char);
            self.advance();
        }
        if self.peek() != Some(&b'}') {
            return Err(LexError {
                message: "unterminated unicode escape".into(),
                line,
                col,
            });
        }
        self.advance();
        let code = u32::from_str_radix(&hex, 16).map_err(|_| LexError {
            message: "invalid unicode escape".into(),
            line,
            col,
        })?;
        char::from_u32(code).ok_or_else(|| LexError {
            message: "invalid unicode scalar value".into(),
            line,
            col,
        })
    }

    fn number(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        while let Some(&c) = self.peek() {
            if c.is_ascii_digit() {
                self.advance();
            } else {
                break;
            }
        }
        let mut kind = TokenKind::Int;
        // A '.' is part of a float literal only when a digit follows it, so
        // future range operators such as '1...5' stay unambiguous.
        if self.peek() == Some(&b'.')
            && self
                .peek_next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            kind = TokenKind::Float;
            self.advance();
            while let Some(&c) = self.peek() {
                if c.is_ascii_digit() {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        let end = self.i;
        let lexeme = self.slice(start, end);
        Ok(self.make_token(kind, &lexeme, line, col, start, end))
    }

    fn ident(&mut self, line: usize, col: usize, start: usize) -> Result<Token, LexError> {
        while let Some(&c) = self.peek() {
            if is_ident_continue(c) {
                self.advance();
            } else {
                break;
            }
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
            "repeat" => TokenKind::Repeat,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "inout" => TokenKind::Inout,
            "match" => TokenKind::Match,
            "when" => TokenKind::When,
            "default" => TokenKind::Default,
            "fallthrough" => TokenKind::Fallthrough,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "return" => TokenKind::Return,
            "show" => TokenKind::Show,
            "alias" => TokenKind::Alias,
            "import" => TokenKind::Import,
            "module" => TokenKind::Module,
            "public" => TokenKind::Public,
            "private" => TokenKind::Private,
            "struct" => TokenKind::Struct,
            "enum" => TokenKind::Enum,
            "class" => TokenKind::Class,
            "case" => TokenKind::Case,
            "init" => TokenKind::Init,
            "deinit" => TokenKind::Deinit,
            "self" => TokenKind::SelfKw,
            "super" => TokenKind::Super,
            "mutating" => TokenKind::Mutating,
            "override" => TokenKind::Override,
            "weak" => TokenKind::Weak,
            "unowned" => TokenKind::Unowned,
            "subscript" => TokenKind::Subscript,
            "as" => TokenKind::As,
            "is" => TokenKind::Is,
            "protocol" => TokenKind::Protocol,
            "extension" => TokenKind::Extension,
            "associatedtype" => TokenKind::AssociatedType,
            "typealias" => TokenKind::TypeAlias,
            "extern" => TokenKind::Extern,
            "Ptr" => TokenKind::PtrType,
            "_" => TokenKind::Underscore,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "nil" => TokenKind::Nil,
            "Int" => TokenKind::IntType,
            "Int8" => TokenKind::Int8Type,
            "Int16" => TokenKind::Int16Type,
            "Int32" => TokenKind::Int32Type,
            "Int64" => TokenKind::Int64Type,
            "UInt" => TokenKind::UIntType,
            "UInt8" => TokenKind::UInt8Type,
            "UInt16" => TokenKind::UInt16Type,
            "UInt32" => TokenKind::UInt32Type,
            "UInt64" => TokenKind::UInt64Type,
            "List" => TokenKind::ListType,
            "Map" => TokenKind::MapType,
            "Char" => TokenKind::CharType,
            "Double" => TokenKind::DoubleType,
            "Float" => TokenKind::FloatType,
            "Bool" => TokenKind::BoolType,
            "String" => TokenKind::StringType,
            "Void" => TokenKind::VoidType,
            _ => TokenKind::Ident,
        };
        Ok(self.make_token(kind, &lexeme, line, col, start, end))
    }

    fn make_token(
        &self,
        kind: TokenKind,
        lexeme: &str,
        line: usize,
        col: usize,
        start: usize,
        end: usize,
    ) -> Token {
        Token {
            kind,
            lexeme: lexeme.to_string(),
            line,
            col,
            start,
            end,
            segments: Vec::new(),
        }
    }

    fn slice(&self, start: usize, end: usize) -> String {
        String::from_utf8_lossy(&self.src[start..end]).to_string()
    }

    fn is_at_end(&self) -> bool {
        self.i >= self.src.len()
    }
    fn peek(&self) -> Option<&u8> {
        self.src.get(self.i)
    }
    fn peek_next(&self) -> Option<&u8> {
        self.src.get(self.i + 1)
    }

    fn advance(&mut self) -> u8 {
        let c = self.src[self.i];
        self.i += 1;
        if c == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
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

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}
fn is_ident_continue(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_trivia_when_requested() {
        let tokens = Lexer::new("// hola\nfn  main")
            .with_trivia(true)
            .tokenize()
            .expect("tokens");
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Comment));
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Whitespace));
        let significant: Vec<_> = tokens
            .iter()
            .filter(|t| !matches!(t.kind, TokenKind::Comment | TokenKind::Whitespace))
            .map(|t| t.kind.clone())
            .collect();
        assert_eq!(
            significant,
            vec![TokenKind::Fn, TokenKind::Ident, TokenKind::Eof]
        );
    }
}

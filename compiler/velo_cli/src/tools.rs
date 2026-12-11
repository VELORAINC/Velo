use std::fs;
use std::path::Path;

use velo_ast::*;

pub use velo_diag::escape_json as json_escape;

fn token_text(kind: &velo_lexer::TokenKind, lexeme: &str) -> String {
    match kind {
        velo_lexer::TokenKind::String => format!("\"{}\"", lexeme),
        velo_lexer::TokenKind::Char => format!("'{}'", lexeme),
        _ => lexeme.to_string(),
    }
}

fn is_word_token(kind: &velo_lexer::TokenKind) -> bool {
    use velo_lexer::TokenKind::*;
    matches!(
        kind,
        Ident
            | Int
            | Float
            | Char
            | String
            | InterpolatedString
            | True
            | False
            | Nil
            | IntType
            | Int8Type
            | Int16Type
            | Int32Type
            | Int64Type
            | UIntType
            | UInt8Type
            | UInt16Type
            | UInt32Type
            | UInt64Type
            | DoubleType
            | FloatType
            | BoolType
            | StringType
            | CharType
            | VoidType
            | PtrType
            | SelfKw
            | Super
    )
}

/// Deterministic token-based formatter. Comments and literals are preserved.
pub fn format_source(src: &str) -> Result<String, String> {
    use std::string::String as StdString;
    use velo_lexer::TokenKind::*;
    let tokens = velo_lexer::Lexer::new(src)
        .with_trivia(true)
        .tokenize()
        .map_err(|e| format!("{}:{}: {}", e.line, e.col, e.message))?;
    let mut out = StdString::new();
    let mut indent = 0usize;
    let mut at_line_start = true;
    let mut prev: Option<velo_lexer::TokenKind> = None;

    let mut newline = |out: &mut StdString, indent: usize| {
        while out.ends_with(' ') || out.ends_with('\n') || out.ends_with('\t') {
            out.pop();
        }
        if !out.is_empty() {
            out.push('\n');
        }
        for _ in 0..indent {
            out.push_str("    ");
        }
    };
    let mut space = |out: &mut StdString| {
        if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
            out.push(' ');
        }
    };

    let mut iter = tokens.into_iter().peekable();
    while let Some(token) = iter.next() {
        match token.kind {
            Eof => break,
            Whitespace => continue,
            Comment => {
                space(&mut out);
                out.push_str(&token.lexeme);
                at_line_start = false;
                prev = None;
                newline(&mut out, indent);
                at_line_start = true;
                continue;
            }
            RBrace => {
                indent = indent.saturating_sub(1);
                newline(&mut out, indent);
                out.push('}');
                at_line_start = false;
                prev = Some(RBrace);
                let mut look = iter.clone();
                let mut next_kind = None;
                while let Some(next) = look.next() {
                    if matches!(next.kind, Whitespace) {
                        continue;
                    }
                    next_kind = Some(next.kind);
                    break;
                }
                if matches!(
                    next_kind,
                    Some(velo_lexer::TokenKind::Else) | Some(velo_lexer::TokenKind::While)
                ) {
                    space(&mut out);
                } else {
                    newline(&mut out, indent);
                    at_line_start = true;
                }
                continue;
            }
            LBrace => {
                space(&mut out);
                out.push('{');
                indent += 1;
                newline(&mut out, indent);
                at_line_start = true;
                prev = Some(LBrace);
                continue;
            }
            Semicolon => {
                out.push(';');
                at_line_start = false;
                prev = Some(Semicolon);
                newline(&mut out, indent);
                at_line_start = true;
                continue;
            }
            Comma => {
                out.push(',');
                out.push(' ');
                at_line_start = false;
                prev = Some(Comma);
                continue;
            }
            RParen | RBracket => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(&token.lexeme);
                at_line_start = false;
                prev = Some(token.kind.clone());
                continue;
            }
            LParen | LBracket | QuestionDot | Dot => {
                out.push_str(&token.lexeme);
                at_line_start = false;
                prev = Some(token.kind.clone());
                continue;
            }
            FatArrow => {
                space(&mut out);
                out.push_str("=> ");
                at_line_start = false;
                prev = Some(FatArrow);
                continue;
            }
            Colon => {
                out.push_str(": ");
                at_line_start = false;
                prev = Some(Colon);
                continue;
            }
            Plus | Minus | Star | Slash | Percent | PlusPercent | MinusPercent | StarPercent
            | Eq | EqEq | BangEq | Lt | Lte | Gt | Gte | AmpAmp | Pipe | PipePipe | Caret | QuestionQuestion
            | Amp => {
                space(&mut out);
                out.push_str(&token_text(&token.kind, &token.lexeme));
                out.push(' ');
                at_line_start = false;
                prev = Some(token.kind.clone());
                continue;
            }
            Bang => {
                if matches!(prev, Some(Ident) | Some(Int) | Some(True) | Some(False)) {
                    out.push(' ');
                }
                out.push('!');
                at_line_start = false;
                prev = Some(Bang);
                continue;
            }
            At => {
                out.push('@');
                at_line_start = false;
                prev = Some(At);
                continue;
            }
            _ => {
                if !at_line_start
                    && !matches!(
                        prev,
                        Some(LParen)
                            | Some(LBracket)
                            | Some(Dot)
                            | Some(QuestionDot)
                            | Some(At)
                            | Some(Bang)
                            | Some(Amp)
                    )
                {
                    space(&mut out);
                }
                out.push_str(&token_text(&token.kind, &token.lexeme));
                at_line_start = false;
                prev = Some(token.kind.clone());
            }
        }
    }
    while out.ends_with(' ') || out.ends_with('\n') {
        out.pop();
    }
    out.push('\n');
    Ok(out)
}

fn span_end_position(src: &str, span: Span) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in src.char_indices() {
        if i >= span.end {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn docs_for(src: &str, span: Span) -> String {
    let lines: Vec<&str> = src.lines().collect();
    if span.line == 0 || span.line > lines.len() {
        return String::new();
    }
    let mut docs = Vec::new();
    let mut i = span.line - 1;
    while i > 0 {
        i -= 1;
        let line = lines[i].trim();
        if let Some(text) = line.strip_prefix("//") {
            docs.push(text.trim().to_string());
        } else if line.is_empty() {
            break;
        } else {
            break;
        }
    }
    docs.reverse();
    docs.join(" ")
}

fn param_list(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| {
            let prefix = if p.inout { "inout " } else { "" };
            let name = match &p.label {
                Some(label) if label != &p.name => format!("{} {}", label, p.name),
                _ => p.name.clone(),
            };
            format!("{}: {}{}", name, prefix, p.ty)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn push_symbol(
    out: &mut Vec<String>,
    kind: &str,
    name: &str,
    signature: &str,
    src: &str,
    span: Span,
) {
    let (end_line, end_col) = span_end_position(src, span);
    out.push(format!(
        "{{\"kind\":\"{}\",\"name\":\"{}\",\"signature\":\"{}\",\"docs\":\"{}\",\"range\":{{\"start\":{{\"line\":{},\"column\":{}}},\"end\":{{\"line\":{},\"column\":{}}}}}}}",
        kind,
        json_escape(name),
        json_escape(signature),
        json_escape(&docs_for(src, span)),
        span.line,
        span.col,
        end_line,
        end_col
    ));
}

pub fn symbols_json(input: &Path) -> Result<String, String> {
    let src = fs::read_to_string(input).map_err(|e| format!("failed to read file: {e}"))?;
    let tokens = velo_lexer::Lexer::new(&src)
        .tokenize()
        .map_err(|e| format!("{}:{}: {}", e.line, e.col, e.message))?;
    let (program, errors) = velo_parser::Parser::new(tokens).parse_program_recover();
    if let Some(first) = errors.first() {
        return Err(format!("{}:{}: {}", first.line, first.col, first.message));
    }
    let mut symbols = Vec::new();
    for f in &program.functions {
        let generics = if f.generic_params.is_empty() {
            String::new()
        } else {
            format!(
                "<{}>",
                f.generic_params
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let sig = format!(
            "fn {}{}({}) => {}",
            f.name,
            generics,
            param_list(&f.params),
            f.return_type
        );
        push_symbol(&mut symbols, "function", &f.name, &sig, &src, f.span);
    }
    for s in &program.structs {
        let sig = format!(
            "struct {}{} {{ {} }}",
            s.name,
            if s.generic_params.is_empty() {
                String::new()
            } else {
                "<...>".into()
            },
            s.fields
                .iter()
                .map(|f| format!("{} {}", f.name, f.ty))
                .collect::<Vec<_>>()
                .join(", ")
        );
        push_symbol(&mut symbols, "struct", &s.name, &sig, &src, s.span);
        for m in &s.methods {
            let sig = format!(
                "fn {}({}) => {}",
                m.name,
                param_list(&m.params),
                m.return_type
            );
            push_symbol(
                &mut symbols,
                "method",
                &format!("{}.{}", s.name, m.name),
                &sig,
                &src,
                m.span,
            );
        }
    }
    for e in &program.enums {
        let sig = format!(
            "enum {} {{ {} }}",
            e.name,
            e.cases
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        );
        push_symbol(&mut symbols, "enum", &e.name, &sig, &src, e.span);
        for m in &e.methods {
            let sig = format!(
                "fn {}({}) => {}",
                m.name,
                param_list(&m.params),
                m.return_type
            );
            push_symbol(
                &mut symbols,
                "method",
                &format!("{}.{}", e.name, m.name),
                &sig,
                &src,
                m.span,
            );
        }
    }
    for c in &program.classes {
        let sig = format!(
            "class {}{} {{ ... }}",
            c.name,
            if c.inherits.is_empty() {
                String::new()
            } else {
                format!(": {}", c.inherits.join(", "))
            }
        );
        push_symbol(&mut symbols, "class", &c.name, &sig, &src, c.span);
        for m in &c.methods {
            let sig = format!(
                "fn {}({}) => {}",
                m.name,
                param_list(&m.params),
                m.return_type
            );
            push_symbol(
                &mut symbols,
                "method",
                &format!("{}.{}", c.name, m.name),
                &sig,
                &src,
                m.span,
            );
        }
    }
    for p in &program.protocols {
        let sig = format!(
            "protocol {}{}",
            p.name,
            if p.inherits.is_empty() {
                String::new()
            } else {
                format!(": {}", p.inherits.join(", "))
            }
        );
        push_symbol(&mut symbols, "protocol", &p.name, &sig, &src, p.span);
        for a in &p.associated {
            push_symbol(
                &mut symbols,
                "associatedtype",
                &format!("{}.{}", p.name, a.name),
                &format!("associatedtype {}", a.name),
                &src,
                a.span,
            );
        }
        for m in &p.methods {
            let sig = format!(
                "fn {}({}) => {}",
                m.name,
                param_list(&m.params),
                m.return_type
            );
            push_symbol(
                &mut symbols,
                "method",
                &format!("{}.{}", p.name, m.name),
                &sig,
                &src,
                m.span,
            );
        }
    }
    for e in &program.extern_functions {
        let sig = format!(
            "extern fn {}({}) => {}",
            e.name,
            param_list(&e.params),
            e.return_type
        );
        push_symbol(&mut symbols, "extern", &e.name, &sig, &src, e.span);
    }
    Ok(format!("{{\"symbols\":[{}]}}", symbols.join(",")))
}

fn token_class(kind: &velo_lexer::TokenKind) -> &'static str {
    use velo_lexer::TokenKind::*;
    match kind {
        Comment => "comment",
        Whitespace => "whitespace",
        Eof => "eof",
        Ident => "identifier",
        Int | Float | Char | String | InterpolatedString | True | False | Nil => "literal",
        IntType | Int8Type | Int16Type | Int32Type | Int64Type | UIntType | UInt8Type
        | UInt16Type | UInt32Type | UInt64Type | ListType | MapType | CharType | DoubleType
        | FloatType | BoolType | StringType | VoidType | PtrType => "type",
        LParen | RParen | LBrace | RBrace | LBracket | RBracket | Comma | Colon | Semicolon
        | Dot | FatArrow | Eq | EqEq | BangEq | Lt | Lte | Gt | Gte | Plus | Minus | Star
        | Slash | Percent | Amp | AmpAmp | Pipe | PipePipe | Caret | PlusPercent | MinusPercent
        | StarPercent | Bang | Question | QuestionQuestion | QuestionDot | DotDotLt
        | DotDotDot | At | Underscore => "punctuation",
        _ => "keyword",
    }
}

fn advance_position(mut line: usize, mut column: usize, text: &str) -> (usize, usize) {
    for ch in text.chars() {
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

/// Token stream for editors. Includes comments and whitespace so a client can
/// color and preserve trivia without linking the Rust lexer.
pub fn tokens_json(input: &Path) -> Result<String, String> {
    let src = fs::read_to_string(input).map_err(|e| format!("failed to read file: {e}"))?;
    let tokens = velo_lexer::Lexer::new(&src)
        .with_trivia(true)
        .tokenize()
        .map_err(|e| format!("{}:{}: {}", e.line, e.col, e.message))?;
    let mut out = String::from("{\"tokens\":[");
    for (i, token) in tokens.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let (end_line, end_col) = advance_position(token.line, token.col, &token.lexeme);
        out.push_str(&format!(
            "{{\"kind\":\"{}\",\"token\":\"{}\",\"text\":\"{}\",\"start\":{},\"end\":{},\"range\":{{\"start\":{{\"line\":{},\"column\":{}}},\"end\":{{\"line\":{},\"column\":{}}}}}}}",
            token_class(&token.kind),
            json_escape(&token.kind.to_string()),
            json_escape(&token.lexeme),
            token.start,
            token.end,
            token.line,
            token.col,
            end_line,
            end_col
        ));
    }
    out.push_str("]}");
    Ok(out)
}

//! Structured diagnostics with stable `E####` codes.
//!
//! Every compiler phase reports through [`Diagnostic`] so the CLI, the editor
//! integration, and future language servers all consume the same shape.

use std::fmt;
use velo_span::{SourceFile, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: String,
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub span: Span,
}

impl Diagnostic {
    pub fn error(file: impl Into<String>, code: impl Into<String>, message: impl Into<String>, span: Span) -> Self {
        Self {
            file: file.into(),
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            span,
        }
    }

    pub fn warning(file: impl Into<String>, code: impl Into<String>, message: impl Into<String>, span: Span) -> Self {
        Self {
            file: file.into(),
            severity: Severity::Warning,
            code: code.into(),
            message: message.into(),
            span,
        }
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"file\":\"{}\",\"severity\":\"{}\",\"code\":\"{}\",\"message\":\"{}\",\"range\":{{\"start\":{{\"line\":{},\"column\":{}}},\"end\":{{\"line\":{},\"column\":{}}}}}}}",
            escape_json(&self.file),
            self.severity,
            escape_json(&self.code),
            escape_json(&self.message),
            self.span.line,
            self.span.col,
            self.span.line,
            self.span.col.saturating_add(1)
        )
    }

    /// Renders a rustc-style snippet using the original source file.
    pub fn render(&self, source: &SourceFile) -> String {
        let line = self.span.line.max(1);
        let col = self.span.col.max(1);
        let line_text = source.line_text(line);
        let line_no = line.to_string();
        let gutter = " ".repeat(line_no.len());
        let caret_pad = " ".repeat(col.saturating_sub(1));
        format!(
            "{}[{}]: {}\n{}--> {}:{}:{}\n{} |\n{} | {}\n{} | {}^",
            self.severity,
            self.code,
            self.message,
            gutter,
            self.file,
            line,
            col,
            gutter,
            line_no,
            line_text,
            gutter,
            caret_pad
        )
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}[{}]: {} ({}:{}:{})",
            self.severity, self.code, self.message, self.file, self.span.line, self.span.col
        )
    }
}

#[derive(Debug, Default, Clone)]
pub struct DiagnosticBag {
    diagnostics: Vec<Diagnostic>,
}

impl DiagnosticBag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn extend(&mut self, diagnostics: impl IntoIterator<Item = Diagnostic>) {
        self.diagnostics.extend(diagnostics);
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn into_vec(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

pub fn diagnostics_json(diagnostics: &[Diagnostic]) -> String {
    let items: Vec<String> = diagnostics.iter().map(Diagnostic::to_json).collect();
    format!("{{\"diagnostics\":[{}]}}", items.join(","))
}

pub fn escape_json(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

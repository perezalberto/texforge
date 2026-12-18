use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

#[derive(Debug, Clone)]
pub struct TexforgeError {
    pub kind: &'static str,
    pub message: String,
    pub span: Option<Span>,
}

impl TexforgeError {
    pub fn new(kind: &'static str, message: impl Into<String>, span: Option<Span>) -> Self {
        Self {
            kind,
            message: message.into(),
            span,
        }
    }

    pub fn lex(message: impl Into<String>, span: Span) -> Self {
        Self::new("SyntaxError", message, Some(span))
    }

    pub fn parse(message: impl Into<String>, span: Span) -> Self {
        Self::new("ParseError", message, Some(span))
    }

    pub fn type_err(message: impl Into<String>, span: Option<Span>) -> Self {
        Self::new("TypeError", message, span)
    }

    pub fn runtime(message: impl Into<String>, span: Option<Span>) -> Self {
        Self::new("RuntimeError", message, span)
    }

    /// Attaches a source file path to an error message while preserving the span.
    pub fn with_module_path(mut self, path: &std::path::Path) -> Self {
        self.message = format!("[{}] {}", path.display(), self.message);
        self
    }
}

impl fmt::Display for TexforgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(span) = self.span {
            write!(f, "{} at {}: {}", self.kind, span, self.message)
        } else {
            write!(f, "{}: {}", self.kind, self.message)
        }
    }
}

impl std::error::Error for TexforgeError {}

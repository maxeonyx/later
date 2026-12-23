//! What's wrong with a program, and where.

/// Bytes `start..end` of the program's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }

    /// The 1-based line this starts on.
    pub fn line(self, text: &str) -> usize {
        1 + text.bytes().take(self.start).filter(|byte| *byte == b'\n').count()
    }
}

/// Why a program won't start.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fault {
    pub span: Span,
    pub message: String,
    /// Where the trouble began, when that's somewhere else.
    pub from: Option<Span>,
}

impl Fault {
    pub fn new(span: Span, message: impl Into<String>) -> Fault {
        Fault { span, message: message.into(), from: None }
    }

    pub fn from(mut self, span: Span) -> Fault {
        self.from = Some(span).filter(|from| *from != self.span);
        self
    }

    pub fn show(&self, text: &str) -> String {
        let from = match self.from {
            Some(from) => format!(" (from line {})", from.line(text)),
            None => String::new(),
        };
        format!("line {}: {}{from}", self.span.line(text), self.message)
    }
}

//! Source locations and byte spans shared by every Braid crate.

use std::fmt;

/// A half-open byte range into a source string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    /// Creates a span. The range is not validated against any source.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// An empty span at `at`.
    pub const fn empty(at: usize) -> Self {
        Self { start: at, end: at }
    }

    /// The length of the span in bytes.
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the span contains no bytes.
    pub const fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// The smallest span covering both inputs.
    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    /// Whether `other` lies entirely inside this span.
    pub fn contains(self, other: Span) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    /// Whether the byte offset lies inside the half-open span.
    pub fn contains_offset(self, offset: usize) -> bool {
        self.start <= offset && offset < self.end
    }

    /// Clamps the span to a source of `len` bytes.
    pub fn clamp(self, len: usize) -> Span {
        let start = self.start.min(len);
        Span::new(start, self.end.clamp(start, len))
    }

    /// Returns the source text covered by the span, if the span is valid.
    pub fn slice<'a>(&self, source: &'a str) -> &'a str {
        source.get(self.start..self.end).unwrap_or("")
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// Computes a 1-based line and column for a byte offset.
pub fn line_col(source: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(source.len());
    let mut line = 1;
    let mut col = 1;
    for ch in source[..offset].chars() {
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_merge_and_contains() {
        let a = Span::new(2, 5);
        let b = Span::new(4, 9);
        let m = a.merge(b);
        assert_eq!(m, Span::new(2, 9));
        assert!(m.contains(a));
        assert!(m.contains(b));
        assert!(!a.contains(m));
        assert!(a.contains_offset(2));
        assert!(!a.contains_offset(5));
    }

    #[test]
    fn span_clamp_handles_out_of_range() {
        assert_eq!(Span::new(3, 99).clamp(10), Span::new(3, 10));
        assert_eq!(Span::new(99, 120).clamp(10), Span::new(10, 10));
    }

    #[test]
    fn line_columns_are_one_based() {
        let src = "ab\ncd\n";
        assert_eq!(line_col(src, 0), (1, 1));
        assert_eq!(line_col(src, 3), (2, 1));
        assert_eq!(line_col(src, 4), (2, 2));
        assert_eq!(line_col(src, 999), (3, 1));
    }

    #[test]
    fn display_is_compact() {
        assert_eq!(Span::new(1, 4).to_string(), "1..4");
        assert!(Span::new(1, 1).is_empty());
        assert_eq!(Span::new(1, 5).len(), 4);
    }
}

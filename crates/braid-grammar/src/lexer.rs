//! Lexer for the Braid grammar DSL.
//!
//! The DSL is deliberately small: directives start with `%`, productions use
//! `name : symbols ;`, alternatives use `|`, actions follow `=>`. Strings are
//! double-quoted, terminal patterns are slash-delimited, and comments are
//! `//`, `#` or `/* ... */`.

use crate::diagnostic::Diagnostic;
use crate::span::Span;

/// One lexical token of the grammar DSL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DslTokenKind {
    Ident(String),
    Directive(String),
    String(String),
    Regex(String),
    Number(u64),
    Colon,
    Semi,
    Pipe,
    Arrow,
    LParen,
    RParen,
    Comma,
    Dollar,
    Eof,
}

impl DslTokenKind {
    pub fn describe(&self) -> String {
        match self {
            DslTokenKind::Ident(s) => format!("identifier `{s}`"),
            DslTokenKind::Directive(s) => format!("directive `%{s}`"),
            DslTokenKind::String(s) => format!("string \"{s}\""),
            DslTokenKind::Regex(s) => format!("pattern /{s}/"),
            DslTokenKind::Number(n) => format!("number {n}"),
            DslTokenKind::Colon => "`:`".into(),
            DslTokenKind::Semi => "`;`".into(),
            DslTokenKind::Pipe => "`|`".into(),
            DslTokenKind::Arrow => "`=>`".into(),
            DslTokenKind::LParen => "`(`".into(),
            DslTokenKind::RParen => "`)`".into(),
            DslTokenKind::Comma => "`,`".into(),
            DslTokenKind::Dollar => "`$`".into(),
            DslTokenKind::Eof => "end of grammar".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DslToken {
    pub kind: DslTokenKind,
    pub span: Span,
}

/// Result of lexing a grammar source. A token stream is always returned; the
/// parser decides whether errors are fatal.
#[derive(Clone, Debug)]
pub struct Lexed {
    pub tokens: Vec<DslToken>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Lexed {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

struct Lexer<'a> {
    src: &'a str,
    chars: Vec<(usize, char)>,
    pos: usize,
    tokens: Vec<DslToken>,
    diagnostics: Vec<Diagnostic>,
    max_errors: usize,
}

/// Lexes a grammar. The source is bounded at one mebibyte.
pub fn lex(src: &str) -> Lexed {
    let mut lexer = Lexer {
        src,
        chars: src.char_indices().collect(),
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
        max_errors: 64,
    };
    if src.len() > 1024 * 1024 {
        lexer.diagnostics.push(Diagnostic::error(
            "G001",
            "grammar source exceeds the 1 MiB limit",
        ));
        lexer.tokens.push(DslToken {
            kind: DslTokenKind::Eof,
            span: Span::empty(src.len()),
        });
        return Lexed {
            tokens: lexer.tokens,
            diagnostics: lexer.diagnostics,
        };
    }
    lexer.run();
    Lexed {
        tokens: lexer.tokens,
        diagnostics: lexer.diagnostics,
    }
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).map(|(_, c)| *c)
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).map(|(_, c)| *c)
    }

    fn byte(&self) -> usize {
        self.chars
            .get(self.pos)
            .map(|(b, _)| *b)
            .unwrap_or(self.src.len())
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn push(&mut self, kind: DslTokenKind, start: usize) {
        self.tokens.push(DslToken {
            kind,
            span: Span::new(start, self.byte()),
        });
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        if self.diagnostics.len() < self.max_errors {
            self.diagnostics
                .push(Diagnostic::error(code, message).with_span(span));
        }
    }

    fn run(&mut self) {
        loop {
            self.skip_trivia();
            let Some(ch) = self.peek() else {
                let at = self.src.len();
                self.tokens.push(DslToken {
                    kind: DslTokenKind::Eof,
                    span: Span::empty(at),
                });
                break;
            };
            let start = self.byte();
            match ch {
                'a'..='z' | 'A'..='Z' | '_' => {
                    self.bump();
                    while matches!(self.peek(), Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_')) {
                        self.bump();
                    }
                    let text = self.src[start..self.byte()].to_string();
                    self.push(DslTokenKind::Ident(text), start);
                }
                '0'..='9' => {
                    self.bump();
                    while matches!(self.peek(), Some('0'..='9')) {
                        self.bump();
                    }
                    let text = &self.src[start..self.byte()];
                    let value = text.parse::<u64>().unwrap_or(u64::MAX);
                    self.push(DslTokenKind::Number(value), start);
                }
                '"' => self.lex_string(start),
                '/' => self.lex_regex_or_comment(start),
                '%' => {
                    self.bump();
                    let name_start = self.byte();
                    if matches!(self.peek(), Some('a'..='z' | 'A'..='Z' | '_')) {
                        self.bump();
                        while matches!(
                            self.peek(),
                            Some('a'..='z' | 'A'..='Z' | '0'..='9' | '_')
                        ) {
                            self.bump();
                        }
                        let name = self.src[name_start..self.byte()].to_string();
                        self.push(DslTokenKind::Directive(name), start);
                    } else {
                        self.error(
                            "G002",
                            "expected a directive name after `%`",
                            Span::new(start, self.byte()),
                        );
                    }
                }
                ':' => {
                    self.bump();
                    self.push(DslTokenKind::Colon, start);
                }
                ';' => {
                    self.bump();
                    self.push(DslTokenKind::Semi, start);
                }
                '|' => {
                    self.bump();
                    self.push(DslTokenKind::Pipe, start);
                }
                '(' => {
                    self.bump();
                    self.push(DslTokenKind::LParen, start);
                }
                ')' => {
                    self.bump();
                    self.push(DslTokenKind::RParen, start);
                }
                ',' => {
                    self.bump();
                    self.push(DslTokenKind::Comma, start);
                }
                '$' => {
                    self.bump();
                    self.push(DslTokenKind::Dollar, start);
                }
                '=' => {
                    self.bump();
                    if self.peek() == Some('>') {
                        self.bump();
                        self.push(DslTokenKind::Arrow, start);
                    } else {
                        self.error(
                            "G003",
                            "expected `=>` for a semantic action",
                            Span::new(start, self.byte()),
                        );
                    }
                }
                other => {
                    self.bump();
                    self.error(
                        "G004",
                        format!("unexpected character `{other}`"),
                        Span::new(start, self.byte()),
                    );
                }
            }
        }
    }

    fn skip_trivia(&mut self) {
        loop {
            match self.peek() {
                Some(ch) if ch.is_whitespace() => {
                    self.bump();
                }
                Some('#') => {
                    while let Some(ch) = self.bump() {
                        if ch == '\n' {
                            break;
                        }
                    }
                }
                Some('/') if self.peek_at(1) == Some('/') => {
                    self.bump();
                    self.bump();
                    while let Some(ch) = self.bump() {
                        if ch == '\n' {
                            break;
                        }
                    }
                }
                Some('/') if self.peek_at(1) == Some('*') => {
                    let start = self.byte();
                    self.bump();
                    self.bump();
                    let mut depth = 1usize;
                    while depth > 0 {
                        match self.peek() {
                            Some('*') if self.peek_at(1) == Some('/') => {
                                self.bump();
                                self.bump();
                                depth -= 1;
                            }
                            Some('/') if self.peek_at(1) == Some('*') => {
                                self.bump();
                                self.bump();
                                depth = depth.saturating_add(1);
                                if depth > 16 {
                                    self.error(
                                        "G005",
                                        "block comments nest too deeply",
                                        Span::new(start, self.byte()),
                                    );
                                    return;
                                }
                            }
                            Some(_) => {
                                self.bump();
                            }
                            None => {
                                self.error(
                                    "G006",
                                    "unterminated block comment",
                                    Span::new(start, self.src.len()),
                                );
                                return;
                            }
                        }
                    }
                }
                _ => return,
            }
        }
    }

    fn lex_string(&mut self, start: usize) {
        self.bump();
        let mut value = String::new();
        loop {
            match self.bump() {
                Some('"') => {
                    self.push(DslTokenKind::String(value), start);
                    return;
                }
                Some('\\') => match self.bump() {
                    Some('n') => value.push('\n'),
                    Some('r') => value.push('\r'),
                    Some('t') => value.push('\t'),
                    Some('\\') => value.push('\\'),
                    Some('"') => value.push('"'),
                    Some('/') => value.push('/'),
                    Some('0') => value.push('\0'),
                    Some(other) => {
                        self.error(
                            "G007",
                            format!("unsupported string escape `\\{other}`"),
                            Span::new(start, self.byte()),
                        );
                        value.push(other);
                    }
                    None => {
                        self.error(
                            "G008",
                            "unterminated string literal",
                            Span::new(start, self.src.len()),
                        );
                        return;
                    }
                },
                Some('\n') => {
                    self.error(
                        "G009",
                        "newline in string literal; use `\\n`",
                        Span::new(start, self.byte()),
                    );
                    value.push('\n');
                }
                Some(ch) => value.push(ch),
                None => {
                    self.error(
                        "G008",
                        "unterminated string literal",
                        Span::new(start, self.src.len()),
                    );
                    return;
                }
            }
            if value.len() > 4096 {
                self.error(
                    "G010",
                    "string literal exceeds 4096 bytes",
                    Span::new(start, self.byte()),
                );
                while let Some(ch) = self.bump() {
                    if ch == '"' {
                        break;
                    }
                }
                return;
            }
        }
    }

    fn lex_regex_or_comment(&mut self, start: usize) {
        if self.peek_at(1) == Some('/') || self.peek_at(1) == Some('*') {
            // `skip_trivia` consumed comments before dispatch, so this is a
            // defensive fallback for an adjacency edge case.
            self.error(
                "G011",
                "comment was not skipped before token dispatch",
                Span::new(start, self.byte()),
            );
            return;
        }
        self.bump();
        let mut pattern = String::new();
        loop {
            match self.bump() {
                Some('/') => {
                    self.push(DslTokenKind::Regex(pattern), start);
                    return;
                }
                Some('\\') => {
                    pattern.push('\\');
                    match self.bump() {
                        Some(ch) => pattern.push(ch),
                        None => {
                            self.error(
                                "G012",
                                "unterminated pattern",
                                Span::new(start, self.src.len()),
                            );
                            return;
                        }
                    }
                }
                Some('\n') => {
                    self.error(
                        "G013",
                        "newline in pattern; escape it as `\\n`",
                        Span::new(start, self.byte()),
                    );
                    return;
                }
                Some(ch) => pattern.push(ch),
                None => {
                    self.error(
                        "G012",
                        "unterminated pattern",
                        Span::new(start, self.src.len()),
                    );
                    return;
                }
            }
            if pattern.len() > 8192 {
                self.error(
                    "G014",
                    "terminal pattern exceeds 8192 bytes",
                    Span::new(start, self.byte()),
                );
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<DslTokenKind> {
        lex(src).tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn lexes_a_small_grammar() {
        let src = r#"
            grammar Calc;
            %token NUMBER /[0-9]+/
            %start expr
            expr : expr "+" term => node("add", $1, $3) | term ;
        "#;
        let lexed = lex(src);
        assert!(!lexed.has_errors(), "{:?}", lexed.diagnostics);
        let kinds = lexed.tokens.iter().map(|t| &t.kind).collect::<Vec<_>>();
        assert!(matches!(kinds[0], DslTokenKind::Ident(s) if s == "grammar"));
        assert!(kinds.contains(&&DslTokenKind::Directive("token".into())));
        assert!(kinds.contains(&&DslTokenKind::Regex("[0-9]+".into())));
        assert!(kinds.contains(&&DslTokenKind::Arrow));
        assert!(kinds.contains(&&DslTokenKind::Dollar));
    }

    #[test]
    fn string_escapes_are_decoded() {
        let lexed = lex(r#""a\nb\t\"c\\d""#);
        assert!(!lexed.has_errors());
        assert_eq!(lexed.tokens[0].kind, DslTokenKind::String("a\nb\t\"c\\d".into()));
    }

    #[test]
    fn comments_are_skipped() {
        let src = "// line\n# another\n/* block /* nested */ end */ %start a";
        let lexed = lex(src);
        assert!(!lexed.has_errors(), "{:?}", lexed.diagnostics);
        assert_eq!(lexed.tokens[0].kind, DslTokenKind::Directive("start".into()));
        assert_eq!(lexed.tokens[1].kind, DslTokenKind::Ident("a".into()));
    }

    #[test]
    fn patterns_keep_escapes() {
        let lexed = lex(r"/[a\/b]+/");
        assert_eq!(lexed.tokens[0].kind, DslTokenKind::Regex(r"[a\/b]+".into()));
    }

    #[test]
    fn unterminated_constructs_are_diagnosed() {
        assert!(lex("\"abc").has_errors());
        assert!(lex("/abc").has_errors());
        assert!(lex("/* abc").has_errors());
        assert!(lex("=").has_errors());
        assert!(lex("é").has_errors());
    }

    #[test]
    fn spans_are_byte_accurate() {
        let lexed = lex("grammar X;");
        assert_eq!(lexed.tokens[0].span, Span::new(0, 7));
        assert_eq!(lexed.tokens[1].span, Span::new(8, 9));
        assert_eq!(lexed.tokens[2].span, Span::new(9, 10));
        assert_eq!(lexed.tokens[3].kind, DslTokenKind::Eof);
        assert_eq!(lexed.tokens[3].span, Span::empty(10));
    }

    #[test]
    fn numbers_are_parsed() {
        assert_eq!(kinds("42")[0], DslTokenKind::Number(42));
        assert_eq!(kinds("999999999999999999999")[0], DslTokenKind::Number(u64::MAX));
    }

    #[test]
    fn import_limit_is_diagnosed() {
        let huge = "x".repeat(1024 * 1024 + 1);
        let lexed = lex(&huge);
        assert!(lexed.has_errors());
        assert_eq!(lexed.tokens.last().unwrap().kind, DslTokenKind::Eof);
    }
}

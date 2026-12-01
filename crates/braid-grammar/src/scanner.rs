//! Bounded terminal scanner.
//!
//! Scanning is longest-match with declaration-order tie breaking. Ignored
//! terminals are skipped before every significant token. Every bound is hard:
//! input size, token count and error count. The scanner never panics and never
//! allocates based on untrusted repetition counts.

use crate::diagnostic::Diagnostic;
use crate::grammar::Grammar;
use crate::span::Span;
use crate::tree::Token;

/// Hard limits applied while tokenizing user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LexLimits {
    pub max_input_bytes: usize,
    pub max_tokens: usize,
    pub max_errors: usize,
}

impl Default for LexLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 256 * 1024,
            max_tokens: 16_384,
            max_errors: 32,
        }
    }
}

impl LexLimits {
    /// Limits suitable for adversarial or fuzz testing.
    pub fn small() -> Self {
        Self {
            max_input_bytes: 64 * 1024,
            max_tokens: 2048,
            max_errors: 4,
        }
    }
}

/// The result of tokenizing an input. Lexical errors do not abort scanning:
/// the caller receives every token found plus diagnostics.
#[derive(Clone, Debug)]
pub struct TokenizeResult {
    pub tokens: Vec<Token>,
    pub errors: Vec<Diagnostic>,
    /// True when a limit stopped scanning before the end of input.
    pub truncated: bool,
    /// Byte length of the scanned input.
    pub input_len: usize,
    /// Spans skipped by ignored terminals. Incremental tokenization uses these
    /// to find a sound restart boundary.
    pub ignored: Vec<Span>,
    /// True when the ignored-span record hit its internal cap; incremental
    /// tokenization must fall back to a full scan.
    pub ignored_truncated: bool,
}

impl TokenizeResult {
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && !self.truncated
    }

    pub fn has_errors(&self) -> bool {
        self.errors.iter().any(Diagnostic::is_error)
    }

    pub fn token_texts(&self) -> Vec<&str> {
        self.tokens.iter().map(|t| t.text.as_str()).collect()
    }
}

impl Grammar {
    /// Tokenizes `input` with default limits.
    pub fn tokenize(&self, input: &str) -> TokenizeResult {
        self.tokenize_with_limits(input, LexLimits::default())
    }

    /// Tokenizes `input` with explicit limits.
    pub fn tokenize_with_limits(&self, input: &str, limits: LexLimits) -> TokenizeResult {
        let mut errors = Vec::new();
        let mut truncated = false;
        let effective_len = input.len().min(limits.max_input_bytes);
        let source = match input.get(..effective_len) {
            Some(s) => s,
            None => {
                // Cut on a UTF-8 boundary to stay sound for multibyte inputs.
                let mut end = effective_len;
                while end > 0 && !input.is_char_boundary(end) {
                    end -= 1;
                }
                &input[..end]
            }
        };
        if input.len() > limits.max_input_bytes {
            truncated = true;
            errors.push(
                Diagnostic::error(
                    "L001",
                    format!("input exceeds the {} byte limit", limits.max_input_bytes),
                )
                .with_span(Span::new(source.len(), source.len())),
            );
        }

        let chars: Vec<char> = source.chars().collect();
        let mut offsets = Vec::with_capacity(chars.len() + 1);
        offsets.push(0usize);
        for (byte, ch) in source.char_indices() {
            offsets.push(byte + ch.len_utf8());
        }
        debug_assert_eq!(offsets.len(), chars.len() + 1);

        let mut tokens = Vec::new();
        let mut ignored_spans: Vec<Span> = Vec::new();
        let mut ignored_truncated = false;
        let mut pos = 0usize;
        let mut error_count = 0usize;
        let significant: Vec<usize> = self
            .terminals
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.ignored)
            .map(|(i, _)| i)
            .collect();
        let ignored: Vec<usize> = self
            .terminals
            .iter()
            .enumerate()
            .filter(|(_, t)| t.ignored)
            .map(|(i, _)| i)
            .collect();

        loop {
            if pos >= chars.len() {
                break;
            }
            // Skip ignored terminals, longest first, repeatedly. A zero-length
            // ignored pattern is rejected by grammar validation; the `end > pos`
            // guard keeps a broken grammar from looping anyway.
            loop {
                let mut best: Option<usize> = None;
                for &index in &ignored {
                    if let Some(term) = self.terminals.get(index) {
                        if let Some(end) = term.pattern.match_len(&chars, pos) {
                            if end > pos && best.map(|b| end > b).unwrap_or(true) {
                                best = Some(end);
                            }
                        }
                    }
                }
                match best {
                    Some(end) => {
                        if ignored_spans.len() < 65_536 {
                            ignored_spans.push(Span::new(offsets[pos], offsets[end]));
                        } else {
                            ignored_truncated = true;
                        }
                        pos = end;
                    }
                    None => break,
                }
            }
            if pos >= chars.len() {
                break;
            }
            if tokens.len() >= limits.max_tokens {
                truncated = true;
                errors.push(
                    Diagnostic::error(
                        "L002",
                        format!("token count exceeds the {} token limit", limits.max_tokens),
                    )
                    .with_span(Span::new(offsets[pos], source.len())),
                );
                break;
            }

            let mut best: Option<(usize, usize)> = None;
            for &index in &significant {
                if let Some(term) = self.terminals.get(index) {
                    if let Some(end) = term.pattern.match_len(&chars, pos) {
                        if end > pos {
                            let better = match best {
                                None => true,
                                Some((best_end, _)) => end > best_end,
                            };
                            if better {
                                best = Some((end, index));
                            }
                        }
                    }
                }
            }

            match best {
                Some((end, terminal)) => {
                    let start_byte = offsets[pos];
                    let end_byte = offsets[end];
                    let text = source[start_byte..end_byte].to_string();
                    tokens.push(Token::new(
                        terminal,
                        text,
                        Span::new(start_byte, end_byte),
                    ));
                    pos = end;
                }
                None => {
                    if error_count < limits.max_errors {
                        error_count += 1;
                        let span = Span::new(offsets[pos], offsets[pos + 1]);
                        let ch = chars[pos];
                        errors.push(
                            Diagnostic::error(
                                "L003",
                                format!("unexpected input `{}`", ch.escape_default()),
                            )
                            .with_span(span)
                            .with_hint("no terminal matches at this position"),
                        );
                    } else if !errors.iter().any(|d| d.code == "L004") {
                        errors.push(
                            Diagnostic::error(
                                "L004",
                                format!(
                                    "more than {} lexical errors; remaining input was skipped",
                                    limits.max_errors
                                ),
                            )
                            .with_span(Span::new(offsets[pos], source.len())),
                        );
                    }
                    pos += 1;
                }
            }
        }

        TokenizeResult {
            tokens,
            errors,
            truncated,
            input_len: input.len(),
            ignored: ignored_spans,
            ignored_truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::Grammar;

    fn calc() -> Grammar {
        Grammar::parse(
            r#"
            %token NUMBER /[0-9]+/
            %token ID /[A-Za-z_][A-Za-z0-9_]*/
            %token PLUS "+"
            %token LPAREN "("
            %token RPAREN ")"
            %ignore WS /[ \t\r\n]+/
            %ignore COMMENT /\/\/[^\n]*/
            s : s PLUS s | LPAREN s RPAREN | NUMBER | ID ;
            "#,
        )
        .unwrap()
    }

    #[test]
    fn longest_match_and_ignores() {
        let g = calc();
        let r = g.tokenize("12 + foo // comment\n (34)");
        assert!(r.ok(), "{:?}", r.errors);
        let texts = r.token_texts();
        assert_eq!(texts, vec!["12", "+", "foo", "(", "34", ")"]);
        assert_eq!(r.tokens[0].span, Span::new(0, 2));
        assert_eq!(r.tokens[2].span, Span::new(5, 8));
        assert_eq!(r.tokens[4].span, Span::new(22, 24));
        assert_eq!(r.tokens[3].span, Span::new(21, 22));
        assert_eq!(r.tokens[5].span, Span::new(24, 25));
    }

    #[test]
    fn keywords_beat_identifiers_by_declaration_order() {
        let g = Grammar::parse(
            "%token IF \"if\"\n%token ID /[a-z]+/\ns : IF | ID ;",
        )
        .unwrap();
        let r = g.tokenize("if iffy");
        assert_eq!(r.tokens[0].terminal, 0);
        assert_eq!(r.tokens[1].terminal, 1);
        assert_eq!(r.tokens[1].text, "iffy");
    }

    #[test]
    fn later_longest_match_beats_earlier_short_match() {
        let g = Grammar::parse(
            "%token A \"a\"\n%token AB \"ab\"\ns : A AB ;",
        )
        .unwrap();
        let r = g.tokenize("ab");
        assert_eq!(r.tokens.len(), 1);
        assert_eq!(r.tokens[0].terminal, 1);
    }

    #[test]
    fn lexical_errors_are_bounded_and_nonfatal() {
        let g = calc();
        let r = g.tokenize_with_limits(
            "12 @ 34 # 56",
            LexLimits {
                max_errors: 1,
                ..LexLimits::default()
            },
        );
        assert!(r.has_errors());
        assert!(r.errors.iter().any(|e| e.code == "L004"));
        assert_eq!(r.token_texts(), vec!["12", "34", "56"]);
    }

    #[test]
    fn token_and_input_limits_are_enforced() {
        let g = calc();
        let r = g.tokenize_with_limits(
            "1 2 3 4 5",
            LexLimits {
                max_tokens: 3,
                ..LexLimits::default()
            },
        );
        assert!(r.truncated);
        assert_eq!(r.tokens.len(), 3);
        assert!(r.errors.iter().any(|e| e.code == "L002"));

        let r = g.tokenize_with_limits(
            "1234567890",
            LexLimits {
                max_input_bytes: 5,
                ..LexLimits::default()
            },
        );
        assert!(r.truncated);
        assert!(r.errors.iter().any(|e| e.code == "L001"));
    }

    #[test]
    fn unicode_spans_are_byte_accurate() {
        let g = Grammar::parse("%token EMOJI /[😀😁]+/\ns : EMOJI ;").unwrap();
        let r = g.tokenize("😀😁");
        assert!(r.ok());
        assert_eq!(r.tokens[0].span, Span::new(0, 8));
        assert_eq!(r.tokens[0].text.chars().count(), 2);
    }

    #[test]
    fn empty_input_and_empty_grammar_terminals() {
        let g = calc();
        let r = g.tokenize("");
        assert!(r.ok());
        assert!(r.tokens.is_empty());
        assert_eq!(r.input_len, 0);
    }

    #[test]
    fn ignored_terminal_that_matches_whole_input_terminates() {
        let g = Grammar::parse("%ignore WS / +/\ns : \"x\" ;").unwrap();
        let r = g.tokenize("   ");
        assert!(r.ok());
        assert!(r.tokens.is_empty());
    }
}

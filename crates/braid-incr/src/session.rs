//! Incremental tokenization.
//!
//! Braid reuses the token prefix that ends at a sound restart boundary, then
//! scans the remaining new input. A restart boundary is the start of a token
//! or ignored span that contains the common-prefix end. Because the scanner
//! has no lexical modes and only looks forward, scanning the suffix from such
//! a boundary is equivalent to scanning the full new input from there. If the
//! old result cannot supply a sound boundary, the session falls back to a full
//! scan.
//!
//! The parser invocation is a full parse. That fallback is deliberate and
//! documented: an incorrect half-invalidated chart would be worse than an
//! honest full parse.

use braid_grammar::{Diagnostic, Grammar, LexLimits, Span, Token};

/// Statistics for one update.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IncrementalStats {
    pub old_bytes: usize,
    pub new_bytes: usize,
    pub prefix_bytes: usize,
    pub relexed_bytes: usize,
    pub reused_prefix_tokens: usize,
    pub relexed_tokens: usize,
    pub reused_suffix_tokens: usize,
    pub full_relex: bool,
    pub changed: bool,
    pub truncated: bool,
}

/// The observable result of updating the input.
#[derive(Clone, Debug)]
pub struct IncrementalUpdate {
    pub stats: IncrementalStats,
}

/// A tokenization session that can be updated in place.
#[derive(Debug)]
pub struct IncrementalSession<'g> {
    grammar: &'g Grammar,
    input: String,
    tokens: Vec<Token>,
    ignored: Vec<Span>,
    ignored_truncated: bool,
    lex_errors: Vec<Diagnostic>,
    truncated: bool,
    limits: LexLimits,
    version: u64,
}

impl<'g> IncrementalSession<'g> {
    pub fn new(grammar: &'g Grammar, input: &str) -> Self {
        Self::with_limits(grammar, input, LexLimits::default())
    }

    pub fn with_limits(grammar: &'g Grammar, input: &str, limits: LexLimits) -> Self {
        let result = grammar.tokenize_with_limits(input, limits);
        Self {
            grammar,
            input: input.to_string(),
            tokens: result.tokens,
            ignored: result.ignored,
            ignored_truncated: result.ignored_truncated,
            lex_errors: result.errors,
            truncated: result.truncated,
            limits,
            version: 0,
        }
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    pub fn ignored(&self) -> &[Span] {
        &self.ignored
    }

    pub fn lex_errors(&self) -> &[Diagnostic] {
        &self.lex_errors
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn limits(&self) -> LexLimits {
        self.limits
    }

    /// Updates the input and reuses as much of the old token prefix as sound.
    pub fn update(&mut self, new_input: &str) -> IncrementalUpdate {
        let old = std::mem::take(&mut self.input);
        let old_len = old.len();
        if old == new_input {
            self.input = old;
            return IncrementalUpdate {
                stats: IncrementalStats {
                    old_bytes: old_len,
                    new_bytes: new_input.len(),
                    prefix_bytes: old_len,
                    relexed_bytes: 0,
                    reused_prefix_tokens: self.tokens.len(),
                    reused_suffix_tokens: 0,
                    relexed_tokens: 0,
                    full_relex: false,
                    changed: false,
                    truncated: self.truncated,
                },
            };
        }
        let new_len = new_input.len();
        let mut prefix = common_prefix_bytes(&old, new_input);
        // Never split a UTF-8 scalar.
        while prefix > 0 && !old.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let had_error_overflow = self.lex_errors.iter().any(|d| d.code == "L004");
        let safe_start = if self.ignored_truncated
            || new_len > self.limits.max_input_bytes
            || had_error_overflow
        {
            0
        } else {
            sound_backoff(&self.tokens, &self.ignored, prefix)
        };
        let full_relex = safe_start == 0;
        let reused: Vec<Token> = self
            .tokens
            .iter()
            .filter(|t| t.span.end <= safe_start)
            .cloned()
            .collect();
        let old_errors: Vec<Diagnostic> = self
            .lex_errors
            .iter()
            .filter(|d| d.span.map(|s| s.end <= safe_start).unwrap_or(false))
            .cloned()
            .collect();

        let tail = &new_input[safe_start..];
        let remaining_tokens = self
            .limits
            .max_tokens
            .saturating_sub(reused.len());
        let tail_limits = LexLimits {
            max_input_bytes: new_input.len(),
            max_tokens: remaining_tokens.max(1),
            max_errors: self.limits.max_errors,
        };
        let mut tail_result = self.grammar.tokenize_with_limits(tail, tail_limits);
        let mut errors = old_errors;
        if safe_start > 0 {
            for token in &mut tail_result.tokens {
                token.span.start = token.span.start.saturating_add(safe_start);
                token.span.end = token.span.end.saturating_add(safe_start);
            }
            for span in &mut tail_result.ignored {
                span.start = span.start.saturating_add(safe_start);
                span.end = span.end.saturating_add(safe_start);
            }
            for diagnostic in &mut tail_result.errors {
                if let Some(span) = &mut diagnostic.span {
                    span.start = span.start.saturating_add(safe_start);
                    span.end = span.end.saturating_add(safe_start);
                }
            }
        }
        errors.extend(tail_result.errors);
        // Error caps are per scan. Reusing a prefix and scanning a tail can
        // otherwise report up to twice the configured number of errors.
        if errors.len() > self.limits.max_errors {
            let first_omitted = errors
                .get(self.limits.max_errors)
                .and_then(|d| d.span)
                .map(|s| s.start)
                .unwrap_or_else(|| prefix.min(new_len));
            errors.truncate(self.limits.max_errors);
            if !errors.iter().any(|d| d.code == "L004") {
                errors.push(
                    Diagnostic::error(
                        "L004",
                        format!(
                            "more than {} lexical errors; remaining input was skipped",
                            self.limits.max_errors
                        ),
                    )
                    .with_span(Span::new(first_omitted.min(new_len), new_len)),
                );
            }
        }
        let reused_prefix_tokens = reused.len();
        let mut tokens = reused;
        let relexed_tokens = tail_result.tokens.len();
        tokens.extend(tail_result.tokens);
        let mut truncated = tail_result.truncated;
        if tokens.len() > self.limits.max_tokens {
            tokens.truncate(self.limits.max_tokens);
            truncated = true;
            errors.push(
                Diagnostic::error(
                    "L002",
                    format!("token count exceeds the {} token limit", self.limits.max_tokens),
                )
                .with_span(Span::new(prefix.min(new_len), new_len)),
            );
        }
        let mut ignored = self
            .ignored
            .iter()
            .copied()
            .filter(|s| s.end <= safe_start)
            .collect::<Vec<_>>();
        ignored.extend(tail_result.ignored);
        self.tokens = tokens;
        self.ignored = ignored;
        self.ignored_truncated = tail_result.ignored_truncated;
        self.lex_errors = errors;
        self.truncated = truncated;
        self.input = new_input.to_string();
        self.version = self.version.saturating_add(1);
        let stats = IncrementalStats {
            old_bytes: old_len,
            new_bytes: new_len,
            prefix_bytes: prefix,
            relexed_bytes: new_len.saturating_sub(safe_start),
            reused_prefix_tokens,
            reused_suffix_tokens: 0,
            relexed_tokens,
            full_relex,
            changed: true,
            truncated,
        };
        IncrementalUpdate { stats }
    }
}

fn common_prefix_bytes(a: &str, b: &str) -> usize {
    let mut i = 0usize;
    let limit = a.len().min(b.len());
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    while i < limit && ab[i] == bb[i] {
        i += 1;
    }
    i
}

/// Finds a boundary at or before `prefix` such that the old suffix from there
/// can be discarded without losing lexical context.
///
/// Regex terminals may span whitespace and comments, so reusing the token
/// immediately before the edit is unsound: a new suffix can extend it. Braid
/// therefore restarts at the latest token or ignored-span start before the
/// common-prefix end. Everything before that start is unchanged, so the
/// scanner's earlier longest-match decisions remain valid.
fn sound_backoff(tokens: &[Token], ignored: &[Span], prefix: usize) -> usize {
    let mut start = 0usize;
    for token in tokens {
        if token.span.start < prefix {
            start = start.max(token.span.start);
        }
    }
    for span in ignored {
        if span.start < prefix {
            start = start.max(span.start);
        }
    }
    start.min(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_grammar::Grammar;

    fn grammar() -> Grammar {
        Grammar::parse(
            r#"
            %token N /[0-9]+/
            %token ID /[a-z]+/
            %token PLUS "+"
            %ignore WS /[ \t\n]+/
            %ignore COMMENT /\/\/[^\n]*/
            s : N | ID | s PLUS s ;
            "#,
        )
        .unwrap()
    }

    fn assert_matches_full(g: &Grammar, session: &IncrementalSession<'_>, input: &str) {
        let full = g.tokenize(input);
        assert_eq!(
            session.tokens(),
            full.tokens.as_slice(),
            "tokens differ for {input:?}"
        );
        assert_eq!(
            session.lex_errors().len(),
            full.errors.len(),
            "error count differs for {input:?}"
        );
        assert_eq!(session.truncated(), full.truncated, "truncation differs");
    }

    #[test]
    fn appending_reuses_the_whole_prefix() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 + 2");
        let update = s.update("1 + 2 + 34");
        assert_matches_full(&g, &s, "1 + 2 + 34");
        assert_eq!(update.stats.reused_prefix_tokens, 2);
        assert_eq!(update.stats.relexed_tokens, 3);
        assert!(update.stats.relexed_bytes > 0);
        assert_eq!(s.version(), 1);
    }

    #[test]
    fn edit_inside_token_backs_off_to_its_start() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 + 234");
        let update = s.update("1 + 2999");
        assert_matches_full(&g, &s, "1 + 2999");
        assert_eq!(update.stats.reused_prefix_tokens, 2);
        assert_eq!(update.stats.relexed_tokens, 1);
    }

    #[test]
    fn edit_inside_comment_backs_off_to_comment_start() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 // comment\n2");
        let before = s.tokens().len();
        let update = s.update("1 // commentX\n2");
        assert_matches_full(&g, &s, "1 // commentX\n2");
        assert_eq!(s.tokens().len(), before);
        assert_eq!(update.stats.reused_prefix_tokens, 1);
    }

    #[test]
    fn edit_at_token_boundary_relexes_that_token() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "ab + cd");
        s.update("ab + ce");
        assert_matches_full(&g, &s, "ab + ce");
        assert_eq!(s.tokens().len(), 3);
    }

    #[test]
    fn unchanged_update_is_a_noop() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 + 2");
        let update = s.update("1 + 2");
        assert!(!update.stats.changed);
        assert_eq!(s.version(), 0);
        assert_eq!(update.stats.reused_prefix_tokens, 3);
    }

    #[test]
    fn unicode_edits_stay_on_char_boundaries() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "ab + é");
        let update = s.update("ab + éé");
        assert_matches_full(&g, &s, "ab + éé");
        assert!(update.stats.prefix_bytes <= "ab + éé".len());
    }

    #[test]
    fn lexical_errors_are_recomputed_for_the_tail() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 @ 2");
        assert!(!s.lex_errors().is_empty());
        s.update("1 @ 2 @ 3");
        assert!(!s.lex_errors().is_empty());
        assert_matches_full(&g, &s, "1 @ 2 @ 3");
    }

    #[test]
    fn token_limit_is_enforced_incrementally() {
        let g = grammar();
        let limits = LexLimits {
            max_tokens: 3,
            ..LexLimits::default()
        };
        let mut s = IncrementalSession::with_limits(&g, "1 2 3 4 5", limits);
        assert!(s.truncated());
        let update = s.update("1 2 3 4 6");
        assert!(update.stats.truncated);
        assert!(s.tokens().len() <= 3);
    }

    #[test]
    fn deterministic_random_edit_sequences_match_full_scan() {
        let g = grammar();
        let mut s = IncrementalSession::new(&g, "1 + 2");
        let mut state = 0x9e37_79b9_u32;
        let alphabet = ['1', '2', '3', 'a', 'b', '+', ' ', '\n', '/', '@'];
        let mut input = s.input().to_string();
        for step in 0..200 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let choice = (state as usize) % 5;
            let pos = (state as usize >> 8) % (input.len() + 1);
            let mut pos = pos;
            while pos > 0 && !input.is_char_boundary(pos) {
                pos -= 1;
            }
            match choice {
                0 if !input.is_empty() => {
                    let end = (pos + 1).min(input.len());
                    let mut end = end;
                    while end > pos && !input.is_char_boundary(end) {
                        end -= 1;
                    }
                    input.replace_range(pos..end, "");
                }
                1 | 2 => {
                    let ch = alphabet[(state as usize >> 16) % alphabet.len()];
                    input.insert(pos, ch);
                }
                3 => {
                    input.push('1');
                }
                _ => {
                    let ch = alphabet[(state as usize >> 20) % alphabet.len()];
                    input.insert(pos, ch);
                }
            }
            let update = s.update(&input);
            assert_matches_full(&g, &s, &input);
            if step % 17 == 0 {
                assert!(update.stats.new_bytes == input.len());
            }
        }
    }
}

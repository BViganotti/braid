//! Bounded, token-level error recovery.
//!
//! Recovery only reports success when a complete Earley parse exists with the
//! recorded edits. Inserted tokens are synthetic and carry empty source spans.
//! The original input and token stream are never modified.

use braid_earley::{EarleyError, EarleyLimits, FailureInfo, parse};
use braid_grammar::{Diagnostic, Grammar, Span, TerminalPattern, Token};

/// One repaired edit, relative to the token stream before it was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Insert {
        /// Token index in the pre-edit stream.
        at: usize,
        terminal: usize,
        text: String,
    },
    Delete {
        span: Span,
        terminal: usize,
        text: String,
    },
}

impl Edit {
    pub fn describe(&self, grammar: &Grammar) -> String {
        match self {
            Edit::Insert {
                at,
                terminal,
                text,
            } => format!(
                "inserted `{text}` ({} ) before token {at}",
                grammar.terminal_name(*terminal)
            ),
            Edit::Delete { span, text, .. } => {
                format!("deleted `{text}` at bytes {span}")
            }
        }
    }
}

/// Recovery bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryOptions {
    pub max_edits: usize,
    pub max_candidates: usize,
    pub max_attempts: usize,
    pub earley: EarleyLimits,
}

impl Default for RecoveryOptions {
    fn default() -> Self {
        Self {
            max_edits: 4,
            max_candidates: 8,
            max_attempts: 40,
            earley: EarleyLimits::default(),
        }
    }
}

/// The outcome of a recovery attempt.
#[derive(Clone, Debug)]
pub struct RecoveryResult {
    /// Token stream with repairs applied (a clone when no repair was needed).
    pub tokens: Vec<Token>,
    pub edits: Vec<Edit>,
    pub recovered: bool,
    pub tree: Option<braid_grammar::ParseNode>,
    pub ambiguity: Option<braid_earley::AmbiguityReport>,
    /// Original failure position and expected sets, when the input failed
    /// before recovery.
    pub failure: Option<FailureInfo>,
    pub attempts: usize,
    pub diagnostics: Vec<Diagnostic>,
}

struct Candidate {
    tokens: Vec<Token>,
    edit: Edit,
}

fn candidate_token_text(grammar: &Grammar, terminal: usize) -> String {
    match grammar.terminal(terminal).map(|t| &t.pattern) {
        Some(TerminalPattern::Literal(text)) => text.clone(),
        _ => format!("<{}>", grammar.terminal_name(terminal)),
    }
}

fn expected_position(tokens: &[Token], failure: &FailureInfo) -> usize {
    failure.furthest.min(tokens.len())
}

fn candidates(
    grammar: &Grammar,
    tokens: &[Token],
    failure: &FailureInfo,
    limit: usize,
) -> Vec<Candidate> {
    if limit == 0 {
        return Vec::new();
    }
    let position = expected_position(tokens, failure);
    let mut out = Vec::new();
    // Prefer removing an unexpected token, starting at the failure point.
    for delete_at in [position, position.saturating_sub(1)] {
        if delete_at >= tokens.len() || out.len() >= limit {
            continue;
        }
        if delete_at == position.saturating_sub(1) && position == 0 {
            continue;
        }
        let token = &tokens[delete_at];
        let mut repaired = tokens.to_vec();
        repaired.remove(delete_at);
        out.push(Candidate {
            tokens: repaired,
            edit: Edit::Delete {
                span: token.span,
                terminal: token.terminal,
                text: token.text.clone(),
            },
        });
    }
    // Then try inserting each expected terminal before the failure position.
    for &terminal in &failure.expected_terminals {
        if out.len() >= limit {
            break;
        }
        if terminal >= grammar.terminals.len() {
            continue;
        }
        let at_byte = tokens
            .get(position)
            .map(|t| t.span.start)
            .or_else(|| tokens.last().map(|t| t.span.end))
            .unwrap_or(0);
        let text = candidate_token_text(grammar, terminal);
        let synthetic = Token::synthetic(terminal, text.clone(), at_byte);
        let mut repaired = tokens.to_vec();
        repaired.insert(position, synthetic);
        out.push(Candidate {
            tokens: repaired,
            edit: Edit::Insert {
                at: position,
                terminal,
                text,
            },
        });
    }
    out
}

/// Attempts to repair a token stream.
pub fn recover(
    grammar: &Grammar,
    tokens: &[Token],
    options: RecoveryOptions,
) -> RecoveryResult {
    let mut working = tokens.to_vec();
    let mut edits: Vec<Edit> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut attempts = 0usize;
    let mut last_failure: Option<FailureInfo> = None;
    let mut tree = None;
    let mut ambiguity = None;
    let mut recovered = false;
    let mut aborted: Option<String> = None;

    loop {
        if attempts >= options.max_attempts {
            aborted = Some(format!(
                "recovery stopped after {} parse attempts",
                options.max_attempts
            ));
            break;
        }
        attempts += 1;
        match parse(grammar, &working, options.earley) {
            Ok(result) => {
                tree = Some(result.tree);
                ambiguity = Some(result.ambiguity);
                recovered = !edits.is_empty();
                break;
            }
            Err(EarleyError::NoParse(info)) => {
                last_failure = Some(info.clone());
                if edits.len() >= options.max_edits {
                    aborted = Some(format!(
                        "recovery stopped after {} edits",
                        options.max_edits
                    ));
                    break;
                }
                let remaining = options.max_attempts.saturating_sub(attempts);
                if remaining == 0 {
                    aborted = Some("recovery parse budget exhausted".to_string());
                    break;
                }
                let candidates = candidates(
                    grammar,
                    &working,
                    &info,
                    options.max_candidates,
                );
                if candidates.is_empty() {
                    aborted = Some("no repair candidates were available".to_string());
                    break;
                }
                let mut success: Option<(Vec<Token>, Edit, braid_earley::EarleyResult)> = None;
                let mut best: Option<(Vec<Token>, Edit, FailureInfo, (usize, usize))> = None;
                for candidate in candidates.into_iter().take(remaining) {
                    attempts += 1;
                    match parse(grammar, &candidate.tokens, options.earley) {
                        Ok(result) => {
                            success = Some((candidate.tokens, candidate.edit, result));
                            break;
                        }
                        Err(EarleyError::NoParse(next)) => {
                            let improvement = next.furthest > info.furthest;
                            let tie_with_shrink = next.furthest == info.furthest
                                && candidate.tokens.len() < working.len();
                            if !improvement && !tie_with_shrink {
                                continue;
                            }
                            let score = (
                                next.furthest,
                                usize::MAX.saturating_sub(candidate.tokens.len()),
                            );
                            let better = best
                                .as_ref()
                                .map(|(_, _, _, existing_score)| score > *existing_score)
                                .unwrap_or(true);
                            if better {
                                best = Some((candidate.tokens, candidate.edit, next, score));
                            }
                        }
                        Err(other) => {
                            diagnostics.push(
                                Diagnostic::warning(
                                    "R001",
                                    format!("candidate repair could not be evaluated: {other}"),
                                )
                                .with_span(Span::empty(
                                    working.get(expected_position(&working, &info))
                                        .map(|t| t.span.start)
                                        .unwrap_or(0),
                                )),
                            );
                        }
                    }
                }
                if let Some((repaired, edit, result)) = success {
                    working = repaired;
                    edits.push(edit);
                    tree = Some(result.tree);
                    ambiguity = Some(result.ambiguity);
                    recovered = true;
                    break;
                }
                if let Some((repaired, edit, _, _)) = best {
                    working = repaired;
                    edits.push(edit);
                    continue;
                }
                aborted = Some("no candidate repair improved the failure position".to_string());
                break;
            }
            Err(other) => {
                aborted = Some(format!("parser could not run: {other}"));
                break;
            }
        }
    }

    for edit in &edits {
        diagnostics.push(
            Diagnostic::warning("R010", edit.describe(grammar))
                .with_optional_span(match edit {
                    Edit::Insert { .. } => None,
                    Edit::Delete { span, .. } => Some(*span),
                }),
        );
    }
    if tree.is_none() {
        let message = match (&aborted, &last_failure) {
            (Some(reason), Some(info)) => {
                format!("could not recover: {reason}; {}", info.describe(grammar))
            }
            (Some(reason), None) => format!("could not recover: {reason}"),
            (None, Some(info)) => format!("could not recover: {}", info.describe(grammar)),
            (None, None) => "could not recover".to_string(),
        };
        diagnostics.push(
            Diagnostic::error("R020", message).with_optional_span(
                last_failure
                    .as_ref()
                    .map(|info| Span::empty(info.furthest)),
            ),
        );
    } else if recovered {
        diagnostics.push(Diagnostic::info(
            "R021",
            format!("recovered with {} edit(s)", edits.len()),
        ));
    }

    RecoveryResult {
        tokens: working,
        edits,
        recovered,
        tree,
        ambiguity,
        failure: last_failure,
        attempts,
        diagnostics,
    }
}

/// Convenience: recover with defaults.
pub fn recover_default(grammar: &Grammar, tokens: &[Token]) -> RecoveryResult {
    recover(grammar, tokens, RecoveryOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_grammar::Grammar;

    fn grammar() -> Grammar {
        Grammar::parse(
            "%token N /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : N PLUS N ;",
        )
        .unwrap()
    }

    fn toks(g: &Grammar, input: &str) -> Vec<Token> {
        let r = g.tokenize(input);
        r.tokens
    }

    #[test]
    fn valid_input_needs_no_repair() {
        let g = grammar();
        let tokens = toks(&g, "1 + 2");
        let result = recover_default(&g, &tokens);
        assert!(result.recovered == false);
        assert!(result.edits.is_empty());
        assert!(result.tree.is_some());
        assert_eq!(result.tokens, tokens);
    }

    #[test]
    fn inserts_a_missing_token_at_end() {
        let g = grammar();
        let tokens = toks(&g, "1 +");
        let result = recover_default(&g, &tokens);
        assert!(result.recovered);
        assert_eq!(result.edits.len(), 1);
        assert!(matches!(result.edits[0], Edit::Insert { .. }));
        assert!(result.tree.is_some());
        assert!(result.tokens.iter().any(|t| t.synthetic));
        assert!(result
            .diagnostics
            .iter()
            .any(|d| d.code == "R010" && d.severity == braid_grammar::Severity::Warning));
    }

    #[test]
    fn deletes_an_extra_token() {
        let g = grammar();
        let tokens = toks(&g, "1 + + 2");
        let result = recover_default(&g, &tokens);
        assert!(result.recovered);
        assert_eq!(result.edits.len(), 1);
        assert!(matches!(result.edits[0], Edit::Delete { .. }));
        assert_eq!(result.tokens.len(), 3);
        assert!(result.tree.is_some());
    }

    #[test]
    fn repairs_require_a_genuine_parse() {
        let g = grammar();
        let tokens = toks(&g, "+ + +");
        let result = recover_default(&g, &tokens);
        // A complete parse is possible by inserting an N at the end and
        // deleting two pluses only if the edit budget allows it. Whether it
        // succeeds or not, it must not claim a fake tree.
        if result.recovered {
            assert!(result.tree.is_some());
            for _ in 0..result.edits.len() {
                assert!(result.attempts <= 40);
            }
        } else {
            assert!(result.tree.is_none());
            assert!(result.diagnostics.iter().any(|d| d.code == "R020"));
        }
    }

    #[test]
    fn multiple_deletions_can_recover() {
        let g = grammar();
        let tokens = toks(&g, "1 + + + 2");
        let result = recover_default(&g, &tokens);
        assert!(result.recovered, "{:?}", result.diagnostics);
        assert!(result.edits.len() >= 1);
        assert!(result.tree.is_some());
    }

    #[test]
    fn limits_are_respected() {
        let g = grammar();
        let tokens = toks(&g, "1 + + + 2");
        let result = recover(
            &g,
            &tokens,
            RecoveryOptions {
                max_edits: 0,
                max_candidates: 0,
                max_attempts: 4,
                ..RecoveryOptions::default()
            },
        );
        assert!(!result.recovered);
        assert!(result.tree.is_none());
        assert!(result.diagnostics.iter().any(|d| d.code == "R020"));
    }

    #[test]
    fn malformed_tokens_do_not_panic() {
        let g = grammar();
        let bad = vec![
            Token::new(99, "?", Span::new(0, 1)),
            Token::new(0, "1", Span::new(1, 2)),
        ];
        let result = recover_default(&g, &bad);
        assert!(!result.recovered);
        assert!(result.tree.is_none());
        assert!(result.attempts >= 1);
    }

    #[test]
    fn edit_descriptions_are_readable() {
        let g = grammar();
        let e = Edit::Insert {
            at: 1,
            terminal: 0,
            text: "N".into(),
        };
        let text = e.describe(&g);
        assert!(text.contains("inserted"));
        assert!(text.contains("before token 1"));
        let d = Edit::Delete {
            span: Span::new(0, 1),
            terminal: 1,
            text: "x".into(),
        };
        assert!(d.describe(&g).contains("deleted"));
    }
}

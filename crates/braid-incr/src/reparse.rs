//! Incremental document wrapper.
//!
//! Tokenization is incremental; parsing deliberately re-runs the full Earley
//! parser so the result is always identical to a clean parse. When the input
//! is unchanged the previous parse result is reused.

use crate::session::{IncrementalSession, IncrementalUpdate};
use braid_earley::{
    AmbiguityReport, EarleyError, EarleyLimits, EarleyResult, EarleyStats, parse,
};
use braid_grammar::{Grammar, ParseNode, Token};

/// The parse outcome of an incremental update.
#[derive(Clone, Debug)]
pub enum IncrementalOutcome {
    Accepted {
        tree: ParseNode,
        ambiguity: AmbiguityReport,
        earley: EarleyStats,
    },
    Rejected {
        error: EarleyError,
        failure_description: String,
    },
}

/// Everything a caller needs after updating an incremental document.
#[derive(Clone, Debug)]
pub struct IncrementalParse {
    pub outcome: IncrementalOutcome,
    pub tokens: Vec<Token>,
    pub update: IncrementalUpdate,
    /// True when the exact previous outcome was reused because the input did
    /// not change.
    pub reused_parse: bool,
}

/// A grammar-bound document with incremental tokenization and cached parses.
#[derive(Debug)]
pub struct IncrementalDocument<'g> {
    grammar: &'g Grammar,
    session: IncrementalSession<'g>,
    last_outcome: Option<IncrementalOutcome>,
    limits: EarleyLimits,
    updates: u64,
    full_parses: u64,
}

impl<'g> IncrementalDocument<'g> {
    pub fn new(grammar: &'g Grammar, input: &str, limits: EarleyLimits) -> Self {
        let mut document = Self {
            grammar,
            session: IncrementalSession::new(grammar, input),
            last_outcome: None,
            limits,
            updates: 0,
            full_parses: 0,
        };
        let _ = document.reparse(input);
        document
    }

    pub fn input(&self) -> &str {
        self.session.input()
    }

    pub fn tokens(&self) -> &[Token] {
        self.session.tokens()
    }

    pub fn last_outcome(&self) -> Option<&IncrementalOutcome> {
        self.last_outcome.as_ref()
    }

    pub fn full_parses(&self) -> u64 {
        self.full_parses
    }

    pub fn updates(&self) -> u64 {
        self.updates
    }

    pub fn session(&self) -> &IncrementalSession<'g> {
        &self.session
    }

    /// Updates the document and parses it. Results always match a fresh full
    /// parse of the same text and grammar.
    pub fn reparse(&mut self, input: &str) -> IncrementalParse {
        let update = self.session.update(input);
        self.updates = self.updates.saturating_add(1);
        if !update.stats.changed {
            if let Some(outcome) = &self.last_outcome {
                return IncrementalParse {
                    outcome: outcome.clone(),
                    tokens: self.session.tokens().to_vec(),
                    update,
                    reused_parse: true,
                };
            }
        }
        self.full_parses = self.full_parses.saturating_add(1);
        let tokens = self.session.tokens().to_vec();
        let outcome = match parse(self.grammar, &tokens, self.limits) {
            Ok(EarleyResult {
                tree,
                ambiguity,
                stats,
            }) => IncrementalOutcome::Accepted {
                tree,
                ambiguity,
                earley: stats,
            },
            Err(error) => {
                let failure_description = match &error {
                    EarleyError::NoParse(info) => info.describe(self.grammar),
                    other => other.to_string(),
                };
                IncrementalOutcome::Rejected {
                    error,
                    failure_description,
                }
            }
        };
        self.last_outcome = Some(outcome.clone());
        IncrementalParse {
            outcome,
            tokens,
            update,
            reused_parse: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_earley::parse as full_parse;
    use braid_grammar::Grammar;

    fn grammar() -> Grammar {
        Grammar::parse(
            r#"
            %token N /[0-9]+/
            %token PLUS "+"
            %ignore WS /[ \t\n]+/
            s : s PLUS s | N ;
            "#,
        )
        .unwrap()
    }

    fn fresh(g: &Grammar, input: &str, limits: EarleyLimits) -> Result<ParseNode, EarleyError> {
        let toks = g.tokenize(input).tokens;
        full_parse(g, &toks, limits).map(|r| r.tree)
    }

    #[test]
    fn incremental_and_full_parse_agree_after_edits() {
        let g = grammar();
        let limits = EarleyLimits::default();
        let mut doc = IncrementalDocument::new(&g, "1 + 2", limits);
        let edits = [
            "1 + 2 + 3",
            "1 + 23",
            "1 + ",
            "1 + 2 * 3",
            "1",
            "",
            "1 + 2",
        ];
        for input in edits {
            let result = doc.reparse(input);
            match (&result.outcome, fresh(&g, input, limits)) {
                (
                    IncrementalOutcome::Accepted { tree, .. },
                    Ok(full),
                ) => assert_eq!(tree, &full, "{input:?}"),
                (IncrementalOutcome::Rejected { .. }, Err(_)) => {}
                _ => panic!("incremental/full disagreement for {input:?}"),
            }
            assert_eq!(doc.session().input(), input);
        }
    }

    #[test]
    fn unchanged_input_reuses_the_parse() {
        let g = grammar();
        let mut doc = IncrementalDocument::new(&g, "1 + 2", EarleyLimits::default());
        assert_eq!(doc.full_parses(), 1);
        let result = doc.reparse("1 + 2");
        assert!(result.reused_parse);
        assert_eq!(doc.full_parses(), 1);
        assert_eq!(doc.updates(), 2);
    }

    #[test]
    fn changed_input_triggers_a_full_parse() {
        let g = grammar();
        let mut doc = IncrementalDocument::new(&g, "1 + 2", EarleyLimits::default());
        let result = doc.reparse("1 + 2 + 3");
        assert!(!result.reused_parse);
        assert_eq!(doc.full_parses(), 2);
        assert!(result.update.stats.reused_prefix_tokens >= 2);
    }

    #[test]
    fn malformed_input_reports_failure_description() {
        let g = grammar();
        let mut doc = IncrementalDocument::new(&g, "1 + 2", EarleyLimits::default());
        let result = doc.reparse("1 + + ");
        match result.outcome {
            IncrementalOutcome::Rejected {
                failure_description, ..
            } => assert!(failure_description.contains("expected") || failure_description.contains("no parse")),
            other => panic!("expected rejection, got {other:?}"),
        }
    }
}

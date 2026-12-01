//! Deterministic LALR(1) parser.
//!
//! The parser refuses unresolved table cells. It never chooses a shift or
//! reduce that the table did not resolve. A reduce cycle is bounded by a step
//! limit, so even a pathological generated table cannot hang the server.

use crate::conflict::{Action, Conflict};
use crate::items::production_len;
use crate::tables::LalrTable;
use braid_grammar::{Grammar, ParseNode, Token};
use std::fmt;

/// Step limits for one parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseLimits {
    pub max_steps: usize,
    pub max_reductions_without_shift: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_steps: 1_000_000,
            max_reductions_without_shift: 50_000,
        }
    }
}

impl ParseLimits {
    pub fn small() -> Self {
        Self {
            max_steps: 2_000,
            max_reductions_without_shift: 200,
        }
    }
}

/// A successful LALR parse.
#[derive(Clone, Debug)]
pub struct LalrResult {
    pub tree: ParseNode,
    pub steps: usize,
    pub shifts: usize,
    pub reductions: usize,
}

/// Structured parser errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LalrError {
    Unexpected {
        token_index: usize,
        terminal: usize,
        state: usize,
        expected: Vec<usize>,
        at_end: bool,
    },
    Conflict {
        token_index: usize,
        terminal: usize,
        state: usize,
        conflict: Conflict,
        expected: Vec<usize>,
    },
    Limit {
        at: usize,
        steps: usize,
        reason: &'static str,
    },
    InvalidToken {
        index: usize,
        terminal: usize,
    },
    TableMismatch,
    Internal(String),
}

impl fmt::Display for LalrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LalrError::Unexpected {
                token_index,
                state,
                expected,
                at_end,
                ..
            } => write!(
                f,
                "unexpected {} at token {} in state {state}; {} expected terminals",
                if *at_end { "end of input" } else { "terminal" },
                token_index,
                expected.len()
            ),
            LalrError::Conflict {
                token_index,
                state,
                ..
            } => write!(
                f,
                "unresolved conflict in state {state} at token {token_index}; the table refuses this cell"
            ),
            LalrError::Limit {
                at,
                steps,
                reason,
            } => write!(f, "{reason} at token {at} after {steps} steps"),
            LalrError::InvalidToken { index, terminal } => {
                write!(f, "token {index} refers to unknown terminal {terminal}")
            }
            LalrError::TableMismatch => {
                write!(f, "LALR table does not match this grammar")
            }
            LalrError::Internal(message) => write!(f, "internal LALR error: {message}"),
        }
    }
}

impl std::error::Error for LalrError {}

impl LalrError {
    pub fn expected_terminals(&self) -> &[usize] {
        match self {
            LalrError::Unexpected { expected, .. } | LalrError::Conflict { expected, .. } => {
                expected
            }
            _ => &[],
        }
    }

    /// Renders the error with terminal names.
    pub fn describe(&self, grammar: &Grammar) -> String {
        match self {
            LalrError::Unexpected {
                token_index,
                terminal,
                state,
                expected,
                at_end,
            } => {
                let expected_names = expected
                    .iter()
                    .take(16)
                    .map(|t| {
                        if *t >= grammar.terminals.len() {
                            "$".to_string()
                        } else {
                            grammar.terminal_name(*t).to_string()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let seen = if *terminal >= grammar.terminals.len() {
                    "end of input".to_string()
                } else {
                    grammar.terminal_name(*terminal).to_string()
                };
                format!(
                    "unexpected {seen} at token {token_index} (state {state}){}; expected: {}",
                    if *at_end { " at end of input" } else { "" },
                    if expected_names.is_empty() {
                        "none".to_string()
                    } else {
                        expected_names
                    }
                )
            }
            LalrError::Conflict {
                token_index,
                state,
                conflict,
                ..
            } => format!(
                "parser refused unresolved conflict in state {state} at token {token_index}: {}",
                conflict.summary(grammar)
            ),
            other => other.to_string(),
        }
    }
}

fn expected_for(table: &LalrTable, state: usize) -> Vec<usize> {
    let mut out = Vec::new();
    if let Some(row) = table.actions.get(state) {
        for (terminal, cell) in row.iter().enumerate() {
            if cell.resolved.is_some() {
                out.push(terminal);
            }
        }
    }
    out
}

/// Parses a token stream with an already-built table.
pub fn parse(
    grammar: &Grammar,
    table: &LalrTable,
    tokens: &[Token],
    limits: ParseLimits,
) -> Result<LalrResult, LalrError> {
    if !table.matches_grammar(grammar) {
        return Err(LalrError::TableMismatch);
    }
    for (index, token) in tokens.iter().enumerate() {
        if token.terminal >= grammar.terminals.len() {
            return Err(LalrError::InvalidToken {
                index,
                terminal: token.terminal,
            });
        }
    }
    let eof = table.eof();
    let input_end = tokens.last().map(|t| t.span.end).unwrap_or(0);
    let mut states: Vec<usize> = vec![0];
    let mut values: Vec<ParseNode> = Vec::new();
    let mut index = 0usize;
    let mut steps = 0usize;
    let mut reductions = 0usize;
    let mut shifts = 0usize;
    let mut without_shift = 0usize;

    loop {
        if steps >= limits.max_steps {
            return Err(LalrError::Limit {
                at: index,
                steps,
                reason: "LALR step limit exceeded",
            });
        }
        steps += 1;
        let (terminal, at_end) = if index < tokens.len() {
            (tokens[index].terminal, false)
        } else {
            (eof, true)
        };
        let state = *states.last().ok_or_else(|| {
            LalrError::Internal("parser state stack became empty".to_string())
        })?;
        let cell = table.cell(state, terminal);
        let action = match cell {
            Some(cell) if cell.resolved.is_some() => cell.resolved.unwrap_or(Action::Accept),
            Some(cell) if cell.conflict.is_some() => {
                let conflict = cell
                    .conflict
                    .and_then(|i| table.conflicts.get(i))
                    .cloned()
                    .ok_or_else(|| {
                        LalrError::Internal("conflict index is out of range".to_string())
                    })?;
                return Err(LalrError::Conflict {
                    token_index: index,
                    terminal,
                    state,
                    conflict,
                    expected: expected_for(table, state),
                });
            }
            _ => {
                return Err(LalrError::Unexpected {
                    token_index: index,
                    terminal,
                    state,
                    expected: expected_for(table, state),
                    at_end,
                });
            }
        };

        match action {
            Action::Shift(target) => {
                if index >= tokens.len() {
                    return Err(LalrError::Internal(
                        "shift action at end of input".to_string(),
                    ));
                }
                let token = &tokens[index];
                values.push(ParseNode::token(
                    token.terminal,
                    index,
                    token.span,
                ));
                states.push(target);
                index += 1;
                shifts += 1;
                without_shift = 0;
            }
            Action::Reduce(production) => {
                without_shift += 1;
                if without_shift > limits.max_reductions_without_shift {
                    return Err(LalrError::Limit {
                        at: index,
                        steps,
                        reason: "consecutive reduction limit exceeded",
                    });
                }
                if production >= grammar.productions.len() {
                    return Err(LalrError::Internal(
                        "attempted to reduce the augmented production".to_string(),
                    ));
                }
                let len = production_len(grammar, production);
                if values.len() < len || states.len() < len + 1 {
                    return Err(LalrError::Internal(
                        "reduce popped past the parser stack".to_string(),
                    ));
                }
                let nodes = values.split_off(values.len() - len);
                states.truncate(states.len() - len);
                let lhs = grammar
                    .production(production)
                    .map(|p| p.lhs)
                    .ok_or_else(|| {
                        LalrError::Internal(format!("unknown production {production}"))
                    })?;
                let current_pos = tokens
                    .get(index)
                    .map(|t| t.span.start)
                    .unwrap_or(input_end);
                let start_byte = nodes.first().map(ParseNode::span).map(|s| s.start).unwrap_or(current_pos);
                let end_byte = nodes.last().map(ParseNode::span).map(|s| s.end).unwrap_or(current_pos);
                let node = ParseNode::branch(
                    production,
                    lhs,
                    start_byte,
                    end_byte,
                    nodes,
                );
                let top = *states.last().ok_or_else(|| {
                    LalrError::Internal("state stack empty after reduce".to_string())
                })?;
                let target = table.goto(top, lhs).ok_or_else(|| {
                    LalrError::Internal(format!(
                        "missing goto from state {top} on nonterminal {}",
                        grammar.nonterminal_name(lhs)
                    ))
                })?;
                states.push(target);
                values.push(node);
                reductions += 1;
            }
            Action::Accept => {
                if !at_end || index != tokens.len() {
                    return Err(LalrError::Internal(
                        "accept action before end of input".to_string(),
                    ));
                }
                if values.len() != 1 {
                    return Err(LalrError::Internal(format!(
                        "accept expected one value, found {}",
                        values.len()
                    )));
                }
                let tree = values.pop().ok_or_else(|| {
                    LalrError::Internal("accept with empty value stack".to_string())
                })?;
                return Ok(LalrResult {
                    tree,
                    steps,
                    shifts,
                    reductions,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{build_default, TableLimits};
    use braid_grammar::{Grammar, Span};

    fn setup(src: &str) -> (Grammar, LalrTable) {
        let g = Grammar::parse(src).unwrap_or_else(|d| panic!("{d:#?}"));
        let t = build_default(&g).unwrap_or_else(|e| panic!("{e}"));
        (g, t)
    }

    fn tokens(g: &Grammar, input: &str) -> Vec<Token> {
        let r = g.tokenize(input);
        assert!(r.ok(), "{:?}", r.errors);
        r.tokens
    }

    fn parse_ok(g: &Grammar, t: &LalrTable, input: &str) -> LalrResult {
        let toks = tokens(g, input);
        parse(g, t, &toks, ParseLimits::default())
            .unwrap_or_else(|e| panic!("parse failed: {}", e.describe(g)))
    }

    fn root_production(tree: &ParseNode) -> usize {
        match tree {
            ParseNode::Branch { production, .. } => *production,
            _ => panic!("root is a token"),
        }
    }

    const UNAMBIGUOUS: &str = r#"
        %token N /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %token LPAREN "("
        %token RPAREN ")"
        %ignore WS / +/
        e : e PLUS t | t ;
        t : t STAR f | f ;
        f : N | LPAREN e RPAREN ;
    "#;

    const PRECEDENCE: &str = r#"
        %token N /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %ignore WS / +/
        %left PLUS
        %left STAR
        e : e PLUS e | e STAR e | N ;
    "#;

    const AMBIGUOUS: &str = r#"
        %token N /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %ignore WS / +/
        e : e PLUS e | e STAR e | N ;
    "#;

    #[test]
    fn parses_layered_expression_with_correct_shape() {
        let (g, t) = setup(UNAMBIGUOUS);
        let r = parse_ok(&g, &t, "1 + 2 * 3");
        assert_eq!(root_production(&r.tree), 0); // e -> e PLUS t
        let mut indices = Vec::new();
        r.tree.token_indices(&mut indices);
        assert_eq!(indices, vec![0, 1, 2, 3, 4]);
        assert_eq!(r.tree.span(), Span::new(0, 9));
        assert!(r.shifts > 0);
        assert!(r.reductions > 0);
    }

    #[test]
    fn precedence_chooses_shift_for_star() {
        let (g, t) = setup(PRECEDENCE);
        let r = parse_ok(&g, &t, "1 + 2 * 3");
        // e -> e PLUS e (p0), right child e -> e STAR e (p1)
        assert_eq!(root_production(&r.tree), 0);
        let right = &r.tree.children()[2];
        assert_eq!(root_production(right), 1);
    }

    #[test]
    fn unresolved_conflict_is_refused_not_guessed() {
        let (g, t) = setup(AMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3");
        match parse(&g, &t, &toks, ParseLimits::default()) {
            Err(LalrError::Conflict { conflict, .. }) => {
                assert!(conflict.is_unresolved());
            }
            other => panic!("expected conflict, got {other:?}"),
        }
    }

    #[test]
    fn lalr_only_grammar_parses_assignment() {
        let (g, t) = setup(
            r#"
            %token STAR "*"
            %token ID /[a-z]+/
            %token EQ "="
            %ignore WS / +/
            s : l EQ r | r ;
            l : STAR r | ID ;
            r : l ;
            "#,
        );
        let r = parse_ok(&g, &t, "* a = b");
        assert!(r.tree.node_count() > 1);
        let mut indices = Vec::new();
        r.tree.token_indices(&mut indices);
        assert_eq!(indices, vec![0, 1, 2, 3]);
    }

    #[test]
    fn syntax_error_reports_expected_terminals() {
        let (g, t) = setup(UNAMBIGUOUS);
        let toks = tokens(&g, "1 +");
        match parse(&g, &t, &toks, ParseLimits::default()) {
            Err(LalrError::Unexpected {
                expected, at_end, ..
            }) => {
                assert!(at_end);
                assert!(expected.contains(&0));
                assert!(parse(&g, &t, &toks, ParseLimits::default())
                    .unwrap_err()
                    .describe(&g)
                    .contains("expected"));
            }
            other => panic!("expected unexpected, got {other:?}"),
        }
    }

    #[test]
    fn empty_nullable_input_parses() {
        let (g, t) = setup("s : | \"a\" ;");
        let r = parse(&g, &t, &[], ParseLimits::default()).unwrap();
        assert_eq!(r.tree.span(), Span::new(0, 0));
        let mut indices = Vec::new();
        r.tree.token_indices(&mut indices);
        assert!(indices.is_empty());
    }

    #[test]
    fn invalid_and_mismatched_inputs_are_errors() {
        let (g, t) = setup("s : \"a\" ;");
        let bad = vec![Token::new(99, "x", Span::new(0, 1))];
        assert!(matches!(
            parse(&g, &t, &bad, ParseLimits::default()),
            Err(LalrError::InvalidToken { .. })
        ));
        let other = Grammar::parse("s : \"a\" \"b\" ;").unwrap();
        assert!(matches!(
            parse(&other, &t, &[], ParseLimits::default()),
            Err(LalrError::TableMismatch)
        ));
    }

    #[test]
    fn step_limits_stop_runaway_parses() {
        let (g, t) = setup(UNAMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3 + 4");
        let err = parse(
            &g,
            &t,
            &toks,
            ParseLimits {
                max_steps: 3,
                ..ParseLimits::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, LalrError::Limit { .. }));
    }

    #[test]
    fn display_and_expected_accessors_work() {
        let (g, t) = setup(UNAMBIGUOUS);
        let toks = tokens(&g, "1 +");
        let err = parse(&g, &t, &toks, ParseLimits::default()).unwrap_err();
        assert!(!err.expected_terminals().is_empty());
        assert!(err.to_string().contains("token"));
        assert!(!g.summary().is_empty());
        assert!(t.item_strings(0, &g).iter().any(|s| s.contains("e ->")));
    }

    #[test]
    fn table_mismatch_does_not_panic() {
        let (g, _) = setup(UNAMBIGUOUS);
        let other = Grammar::parse("s : \"a\" ;").unwrap();
        let table = crate::tables::build(
            &other,
            TableLimits {
                max_canonical_states: 500,
                max_items_per_state: 500,
                max_cells: 50_000,
            },
        )
        .unwrap();
        assert!(matches!(
            parse(&g, &table, &[], ParseLimits::default()),
            Err(LalrError::TableMismatch)
        ));
    }
}

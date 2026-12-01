//! The analysis pipeline used by the Studio.
//!
//! One call parses the grammar, tokenizes the input, runs Earley, builds and
//! runs LALR(1), constructs an AST, and attempts bounded recovery on parser
//! failure. Every view in the browser is derived from this single report; there
//! are no hard-coded demo results.

use crate::json::Json;
use braid_ast::AstBuilder;
use braid_earley::{
    EarleyError, EarleyLimits, EarleyResult, FailureInfo, parse as earley_parse,
};
use braid_grammar::{Diagnostic, Grammar, ParseNode, Span, Token};
use braid_incr::{RecoveryOptions, recover};
use braid_lalr::{
    LalrError, LalrTable, ParseLimits, TableError, TableLimits, build as build_table,
    parse as lalr_parse,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalyzeOptions {
    pub include_recovery: bool,
    pub max_states_export: usize,
    pub max_conflicts_export: usize,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            include_recovery: true,
            max_states_export: 300,
            max_conflicts_export: 300,
        }
    }
}

/// Compact metadata for SSE/log display.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub grammar_ok: bool,
    pub earley_accepted: bool,
    pub lalr_built: bool,
    pub lalr_clean: bool,
    pub lalr_accepted: bool,
    pub ambiguous: bool,
    pub unresolved_conflicts: usize,
    pub tokens: usize,
    pub lex_errors: usize,
    pub recovered: bool,
    pub total_ms: f64,
}

impl Summary {
    pub fn to_json(&self) -> Json {
        Json::object()
            .with("grammar_ok", Json::Bool(self.grammar_ok))
            .with("earley_accepted", Json::Bool(self.earley_accepted))
            .with("lalr_built", Json::Bool(self.lalr_built))
            .with("lalr_clean", Json::Bool(self.lalr_clean))
            .with("lalr_accepted", Json::Bool(self.lalr_accepted))
            .with("ambiguous", Json::Bool(self.ambiguous))
            .with(
                "unresolved_conflicts",
                Json::uint(self.unresolved_conflicts),
            )
            .with("tokens", Json::uint(self.tokens))
            .with("lex_errors", Json::uint(self.lex_errors))
            .with("recovered", Json::Bool(self.recovered))
            .with("total_ms", Json::number(self.total_ms))
    }
}

#[derive(Debug)]
pub struct AnalysisReport {
    pub json: Json,
    pub summary: Summary,
}

fn ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 1000.0 * 1000.0).round() / 1000.0
}

fn elapsed(start: Instant) -> Duration {
    start.elapsed()
}

fn span_json(span: Span) -> Json {
    Json::object()
        .with("start", Json::uint(span.start))
        .with("end", Json::uint(span.end))
}

fn diagnostics_json(diagnostics: &[Diagnostic]) -> Json {
    Json::Array(
        diagnostics
            .iter()
            .map(|d| {
                let mut obj = Json::object()
                    .with("severity", Json::string(d.severity.as_str()))
                    .with("code", Json::string(d.code))
                    .with("message", Json::string(d.message.clone()));
                if let Some(span) = d.span {
                    obj = obj.with("span", span_json(span));
                }
                if let Some(hint) = &d.hint {
                    obj = obj.with("hint", Json::string(hint.clone()));
                }
                obj
            })
            .collect(),
    )
}

fn grammar_json(grammar: &Grammar, diagnostics: &[Diagnostic]) -> Json {
    let terminals = grammar
        .terminals
        .iter()
        .map(|t| {
            let precedence = match t.precedence {
                Some(p) => Json::object()
                    .with("level", Json::uint(p.level as usize))
                    .with("assoc", Json::string(p.assoc.as_str())),
                None => Json::Null,
            };
            Json::object()
                .with("index", Json::uint(t.index))
                .with("name", Json::string(t.name.clone()))
                .with("display", Json::string(t.display()))
                .with("ignored", Json::Bool(t.ignored))
                .with("declared", Json::Bool(t.declared))
                .with("precedence", precedence)
                .with("span", span_json(t.span))
        })
        .collect();
    let nonterminals = grammar
        .nonterminals
        .iter()
        .map(|n| {
            Json::object()
                .with("index", Json::uint(n.index))
                .with("name", Json::string(n.name.clone()))
                .with("span", span_json(n.span))
        })
        .collect();
    let productions = grammar
        .productions
        .iter()
        .map(|p| {
            let rhs = p
                .rhs
                .iter()
                .map(|sym| match sym {
                    braid_grammar::Symbol::Terminal(t) => Json::object()
                        .with("kind", Json::string("terminal"))
                        .with("index", Json::uint(*t))
                        .with("name", Json::string(grammar.terminal_name(*t))),
                    braid_grammar::Symbol::Nonterminal(n) => Json::object()
                        .with("kind", Json::string("nonterminal"))
                        .with("index", Json::uint(*n))
                        .with("name", Json::string(grammar.nonterminal_name(*n))),
                })
                .collect();
            let precedence = match p.precedence {
                Some(prec) => Json::object()
                    .with("level", Json::uint(prec.level as usize))
                    .with("assoc", Json::string(prec.assoc.as_str())),
                None => Json::Null,
            };
            Json::object()
                .with("id", Json::uint(p.id))
                .with("lhs", Json::uint(p.lhs))
                .with("lhs_name", Json::string(grammar.nonterminal_name(p.lhs)))
                .with("rhs", Json::Array(rhs))
                .with("precedence", precedence)
                .with("action", Json::string(p.action.to_source()))
                .with("display", Json::string(p.display(grammar)))
                .with("span", span_json(p.span))
        })
        .collect();
    Json::object()
        .with("name", Json::string(grammar.name.clone()))
        .with("start", Json::uint(grammar.start))
        .with("start_name", Json::string(grammar.nonterminal_name(grammar.start)))
        .with("terminal_count", Json::uint(grammar.terminals.len()))
        .with("nonterminal_count", Json::uint(grammar.nonterminals.len()))
        .with("production_count", Json::uint(grammar.productions.len()))
        .with("max_precedence", Json::uint(grammar.max_precedence as usize))
        .with("summary", Json::string(grammar.summary()))
        .with("terminals", Json::Array(terminals))
        .with("nonterminals", Json::Array(nonterminals))
        .with("productions", Json::Array(productions))
        .with("diagnostics", diagnostics_json(diagnostics))
}

fn tokens_json(grammar: &Grammar, tokens: &[Token]) -> Json {
    Json::Array(
        tokens
            .iter()
            .enumerate()
            .map(|(index, token)| {
                Json::object()
                    .with("index", Json::uint(index))
                    .with("terminal", Json::uint(token.terminal))
                    .with("name", Json::string(grammar.terminal_name(token.terminal)))
                    .with("text", Json::string(token.text.clone()))
                    .with("span", span_json(token.span))
                    .with("synthetic", Json::Bool(token.synthetic))
            })
            .collect(),
    )
}

fn terminal_name(grammar: &Grammar, terminal: usize) -> String {
    if terminal >= grammar.terminals.len() {
        "$".to_string()
    } else {
        grammar.terminal_name(terminal).to_string()
    }
}

fn tree_json(node: &ParseNode, grammar: &Grammar, tokens: &[Token]) -> Json {
    match node {
        ParseNode::Token {
            terminal,
            index,
            span,
        } => Json::object()
            .with("kind", Json::string("token"))
            .with("terminal", Json::uint(*terminal))
            .with("terminal_name", Json::string(terminal_name(grammar, *terminal)))
            .with(
                "text",
                Json::string(
                    tokens
                        .get(*index)
                        .map(|t| t.text.clone())
                        .unwrap_or_default(),
                ),
            )
            .with("token_index", Json::uint(*index))
            .with("span", span_json(*span)),
        ParseNode::Branch {
            production,
            lhs,
            start,
            end,
            children,
        } => Json::object()
            .with("kind", Json::string("branch"))
            .with("production", Json::uint(*production))
            .with("rule", Json::uint(*lhs))
            .with("rule_name", Json::string(grammar.nonterminal_name(*lhs)))
            .with(
                "production_text",
                Json::string(
                    grammar
                        .production(*production)
                        .map(|p| p.display(grammar))
                        .unwrap_or_default(),
                ),
            )
            .with("span", span_json(Span::new(*start, *end)))
            .with(
                "children",
                Json::Array(
                    children
                        .iter()
                        .map(|child| tree_json(child, grammar, tokens))
                        .collect(),
                ),
            ),
    }
}

fn failure_json(grammar: &Grammar, info: &FailureInfo) -> Json {
    Json::object()
        .with("furthest", Json::uint(info.furthest))
        .with("at_end", Json::Bool(info.at_end))
        .with(
            "expected_terminals",
            Json::Array(
                info.expected_terminals
                    .iter()
                    .map(|t| {
                        Json::object()
                            .with("index", Json::uint(*t))
                            .with("name", Json::string(terminal_name(grammar, *t)))
                    })
                    .collect(),
            ),
        )
        .with(
            "expected_names",
            Json::Array(
                info.expected_terminals
                    .iter()
                    .map(|t| Json::string(terminal_name(grammar, *t)))
                    .collect(),
            ),
        )
        .with(
            "expected_nonterminals",
            Json::Array(
                info.expected_nonterminals
                    .iter()
                    .map(|n| Json::string(grammar.nonterminal_name(*n)))
                    .collect(),
            ),
        )
        .with("description", Json::string(info.describe(grammar)))
}

fn earley_error_json(grammar: &Grammar, error: &EarleyError) -> Json {
    match error {
        EarleyError::NoParse(info) => Json::object()
            .with("kind", Json::string("no-parse"))
            .with("message", Json::string(info.describe(grammar)))
            .with("failure", failure_json(grammar, info)),
        EarleyError::Limit { kind, at, states } => Json::object()
            .with("kind", Json::string("limit"))
            .with("limit", Json::string(kind.as_str()))
            .with("at", Json::uint(*at))
            .with("states", Json::uint(*states))
            .with("message", Json::string(error.to_string())),
        EarleyError::InvalidToken { index, terminal } => Json::object()
            .with("kind", Json::string("invalid-token"))
            .with("index", Json::uint(*index))
            .with("terminal", Json::uint(*terminal))
            .with("message", Json::string(error.to_string())),
        EarleyError::Materialize(message) => Json::object()
            .with("kind", Json::string("materialize"))
            .with("message", Json::string(message.clone())),
    }
}

fn earley_json(
    grammar: &Grammar,
    tokens: &[Token],
    result: &Result<EarleyResult, EarleyError>,
) -> Json {
    match result {
        Ok(result) => {
            let ambiguity = &result.ambiguity;
            let witness = ambiguity.witness.as_ref().map(|w| {
                Json::object()
                    .with("nonterminal", Json::uint(w.nonterminal))
                    .with(
                        "nonterminal_name",
                        Json::string(grammar.nonterminal_name(w.nonterminal)),
                    )
                    .with("span", span_json(w.span))
                    .with("first_production", Json::uint(w.first_production))
                    .with("second_production", Json::uint(w.second_production))
                    .with("full", Json::Bool(w.full))
                    .with("first", tree_json(&w.first, grammar, tokens))
                    .with("second", tree_json(&w.second, grammar, tokens))
            });
            Json::object()
                .with("accepted", Json::Bool(true))
                .with("tree", tree_json(&result.tree, grammar, tokens))
                .with(
                    "stats",
                    Json::object()
                        .with("states", Json::uint(result.stats.states))
                        .with("sets", Json::uint(result.stats.sets))
                        .with("max_set_states", Json::uint(result.stats.max_set_states))
                        .with("derivations", Json::uint(result.stats.derivations))
                        .with("completion_spans", Json::uint(result.stats.completion_spans))
                        .with("ambiguous_nodes", Json::uint(result.stats.ambiguous_nodes)),
                )
                .with(
                    "ambiguity",
                    Json::object()
                        .with("ambiguous", Json::Bool(ambiguity.ambiguous))
                        .with("ambiguous_nodes", Json::uint(ambiguity.ambiguous_nodes))
                        .with("truncated", Json::Bool(ambiguity.truncated))
                        .with(
                            "note",
                            ambiguity
                                .note
                                .as_ref()
                                .map(|n| Json::string(n.clone()))
                                .unwrap_or(Json::Null),
                        )
                        .with("witness", witness.unwrap_or(Json::Null)),
                )
                .with("error", Json::Null)
        }
        Err(error) => Json::object()
            .with("accepted", Json::Bool(false))
            .with("tree", Json::Null)
            .with(
                "stats",
                Json::object()
                    .with("states", Json::uint(0))
                    .with("sets", Json::uint(0))
                    .with("max_set_states", Json::uint(0))
                    .with("derivations", Json::uint(0))
                    .with("completion_spans", Json::uint(0))
                    .with("ambiguous_nodes", Json::uint(0)),
            )
            .with(
                "ambiguity",
                Json::object()
                    .with("ambiguous", Json::Bool(false))
                    .with("ambiguous_nodes", Json::uint(0))
                    .with("truncated", Json::Bool(false))
                    .with("note", Json::Null)
                    .with("witness", Json::Null),
            )
            .with("error", earley_error_json(grammar, error)),
    }
}

fn conflicts_json(
    grammar: &Grammar,
    table: &LalrTable,
    limit: usize,
) -> (Json, bool) {
    let mut items = Vec::new();
    let mut truncated = false;
    for conflict in &table.conflicts {
        if items.len() >= limit {
            truncated = true;
            break;
        }
        items.push(
            Json::object()
                .with("state", Json::uint(conflict.state))
                .with("terminal", Json::uint(conflict.terminal))
                .with("terminal_name", Json::string(conflict.term_name(grammar)))
                .with("kind", Json::string(conflict.kind.as_str()))
                .with(
                    "actions",
                    Json::Array(
                        conflict
                            .actions
                            .iter()
                            .map(|a| Json::string(a.render(grammar)))
                            .collect(),
                    ),
                )
                .with(
                    "resolved",
                    conflict
                        .resolved
                        .map(|a| Json::string(a.render(grammar)))
                        .unwrap_or(Json::Null),
                )
                .with("resolution", Json::string(conflict.resolution.as_str()))
                .with("unresolved", Json::Bool(conflict.is_unresolved()))
                .with("explanation", Json::string(conflict.explanation.clone()))
                .with("summary", Json::string(conflict.summary(grammar))),
        );
    }
    (Json::Array(items), truncated)
}

fn states_json(grammar: &Grammar, table: &LalrTable, limit: usize) -> (Json, bool) {
    let truncated = table.states.len() > limit;
    let states = table
        .states
        .iter()
        .take(limit)
        .map(|state| {
            Json::object()
                .with("id", Json::uint(state.id))
                .with(
                    "items",
                    Json::Array(
                        state
                            .item_strings(grammar)
                            .into_iter()
                            .map(Json::string)
                            .collect(),
                    ),
                )
                .with(
                    "kernel",
                    Json::Array(
                        state
                            .kernel_strings(grammar)
                            .into_iter()
                            .map(Json::string)
                            .collect(),
                    ),
                )
                .with(
                    "transitions",
                    Json::Array(
                        state
                            .transition_strings(grammar)
                            .into_iter()
                            .map(Json::string)
                            .collect(),
                    ),
                )
                .with(
                    "actions",
                    Json::Array(
                        table
                            .action_summary(state.id, grammar)
                            .into_iter()
                            .map(Json::string)
                            .collect(),
                    ),
                )
        })
        .collect();
    (Json::Array(states), truncated)
}

fn lalr_error_json(grammar: &Grammar, error: &LalrError) -> Json {
    match error {
        LalrError::Unexpected {
            token_index,
            terminal,
            state,
            expected,
            at_end,
        } => Json::object()
            .with("kind", Json::string("unexpected"))
            .with("token_index", Json::uint(*token_index))
            .with("terminal", Json::uint(*terminal))
            .with("terminal_name", Json::string(terminal_name(grammar, *terminal)))
            .with("state", Json::uint(*state))
            .with("at_end", Json::Bool(*at_end))
            .with(
                "expected",
                Json::Array(
                    expected
                        .iter()
                        .map(|t| {
                            Json::object()
                                .with("index", Json::uint(*t))
                                .with("name", Json::string(terminal_name(grammar, *t)))
                        })
                        .collect(),
                ),
            )
            .with("message", Json::string(error.describe(grammar))),
        LalrError::Conflict {
            token_index,
            terminal,
            state,
            conflict,
            expected,
        } => Json::object()
            .with("kind", Json::string("conflict"))
            .with("token_index", Json::uint(*token_index))
            .with("terminal", Json::uint(*terminal))
            .with("terminal_name", Json::string(terminal_name(grammar, *terminal)))
            .with("state", Json::uint(*state))
            .with("conflict", Json::string(conflict.summary(grammar)))
            .with(
                "expected",
                Json::Array(expected.iter().map(|t| Json::uint(*t)).collect()),
            )
            .with("message", Json::string(error.describe(grammar))),
        other => Json::object()
            .with("kind", Json::string("error"))
            .with("message", Json::string(other.to_string())),
    }
}

fn lalr_json(
    grammar: &Grammar,
    tokens: &[Token],
    options: AnalyzeOptions,
) -> Json {
    match build_table(grammar, TableLimits::default()) {
        Ok(table) => {
            let (states, states_truncated) =
                states_json(grammar, &table, options.max_states_export);
            let (conflicts, conflicts_truncated) =
                conflicts_json(grammar, &table, options.max_conflicts_export);
            let parse_result = lalr_parse(grammar, &table, tokens, ParseLimits::default());
            let parse_json = match &parse_result {
                Ok(result) => Json::object()
                    .with("accepted", Json::Bool(true))
                    .with("tree", tree_json(&result.tree, grammar, tokens))
                    .with("steps", Json::uint(result.steps))
                    .with("shifts", Json::uint(result.shifts))
                    .with("reductions", Json::uint(result.reductions))
                    .with("error", Json::Null),
                Err(error) => Json::object()
                    .with("accepted", Json::Bool(false))
                    .with("tree", Json::Null)
                    .with("steps", Json::uint(0))
                    .with("shifts", Json::uint(0))
                    .with("reductions", Json::uint(0))
                    .with("error", lalr_error_json(grammar, error)),
            };
            Json::object()
                .with("built", Json::Bool(true))
                .with("clean", Json::Bool(table.is_clean()))
                .with("unresolved_conflicts", Json::uint(table.unresolved_count()))
                .with(
                    "stats",
                    Json::object()
                        .with("canonical_states", Json::uint(table.stats.canonical_states))
                        .with("states", Json::uint(table.stats.states))
                        .with("items", Json::uint(table.stats.items))
                        .with("transitions", Json::uint(table.stats.transitions))
                        .with("cells", Json::uint(table.stats.cells))
                        .with("conflicts", Json::uint(table.stats.conflicts))
                        .with(
                            "unresolved_conflicts",
                            Json::uint(table.stats.unresolved_conflicts),
                        ),
                )
                .with("states", states)
                .with("states_truncated", Json::Bool(states_truncated))
                .with("conflicts", conflicts)
                .with("conflicts_truncated", Json::Bool(conflicts_truncated))
                .with("parse", parse_json)
                .with("error", Json::Null)
        }
        Err(error) => {
            let message = match &error {
                TableError::TooManyStates { limit } => {
                    format!("canonical LR(1) state limit {limit} exceeded")
                }
                TableError::TooManyItems { state, limit } => {
                    format!("item limit {limit} exceeded in state {state}")
                }
                TableError::TooManyCells {
                    states,
                    terminals,
                    limit,
                } => format!(
                    "table would need {} cells (limit {limit})",
                    states.saturating_mul(*terminals)
                ),
                TableError::Internal(message) => message.clone(),
            };
            Json::object()
                .with("built", Json::Bool(false))
                .with("clean", Json::Bool(false))
                .with("unresolved_conflicts", Json::uint(0))
                .with("stats", Json::Null)
                .with("states", Json::Array(Vec::new()))
                .with("states_truncated", Json::Bool(false))
                .with("conflicts", Json::Array(Vec::new()))
                .with("conflicts_truncated", Json::Bool(false))
                .with("parse", Json::Null)
                .with("error", Json::object().with("message", Json::string(message)))
        }
    }
}

fn ast_json(grammar: &Grammar, tokens: &[Token], tree: &ParseNode, strategy: &str) -> Json {
    match AstBuilder::new(grammar).build_with_tokens(tree, tokens) {
        Ok(node) => {
            let json = Json::parse(&node.to_json()).unwrap_or(Json::Null);
            let reconstructed = braid_ast::reconstruct(&node);
            let expected: String = tokens.iter().map(|t| t.text.as_str()).collect();
            Json::object()
                .with("available", Json::Bool(true))
                .with("strategy", Json::string(strategy))
                .with("tree", json)
                .with("node_count", Json::uint(braid_ast::count_nodes(&node)))
                .with("depth", Json::uint(braid_ast::depth(&node)))
                .with("leaf_count", Json::uint(braid_ast::leaf_count(&node)))
                .with("round_trip", Json::Bool(reconstructed == expected))
                .with("reconstructed", Json::string(reconstructed))
                .with("error", Json::Null)
        }
        Err(error) => Json::object()
            .with("available", Json::Bool(false))
            .with("strategy", Json::string(strategy))
            .with("tree", Json::Null)
            .with("node_count", Json::uint(0))
            .with("depth", Json::uint(0))
            .with("leaf_count", Json::uint(0))
            .with("round_trip", Json::Bool(false))
            .with("reconstructed", Json::string(""))
            .with("error", Json::string(error.to_string())),
    }
}

fn recovery_json(grammar: &Grammar, tokens: &[Token], failed: bool) -> Json {
    if !failed {
        return Json::object()
            .with("attempted", Json::Bool(false))
            .with("recovered", Json::Bool(false))
            .with("edits", Json::Array(Vec::new()))
            .with("tree", Json::Null)
            .with("ast", Json::Null)
            .with("attempts", Json::uint(0))
            .with("diagnostics", Json::Array(Vec::new()))
            .with("failure", Json::Null);
    }
    let options = RecoveryOptions::default();
    let result = recover(grammar, tokens, options);
    let edits = result
        .edits
        .iter()
        .map(|edit| match edit {
            braid_incr::Edit::Insert {
                at,
                terminal,
                text,
            } => Json::object()
                .with("kind", Json::string("insert"))
                .with("at", Json::uint(*at))
                .with("terminal", Json::uint(*terminal))
                .with("terminal_name", Json::string(terminal_name(grammar, *terminal)))
                .with("text", Json::string(text.clone()))
                .with("span", Json::Null),
            braid_incr::Edit::Delete {
                span,
                terminal,
                text,
            } => Json::object()
                .with("kind", Json::string("delete"))
                .with("terminal", Json::uint(*terminal))
                .with("terminal_name", Json::string(terminal_name(grammar, *terminal)))
                .with("text", Json::string(text.clone()))
                .with("span", span_json(*span)),
        })
        .collect();
    let tree = result
        .tree
        .as_ref()
        .map(|tree| tree_json(tree, grammar, &result.tokens))
        .unwrap_or(Json::Null);
    let ast = result
        .tree
        .as_ref()
        .map(|tree| ast_json(grammar, &result.tokens, tree, "recovered"))
        .unwrap_or(Json::Null);
    Json::object()
        .with("attempted", Json::Bool(true))
        .with("recovered", Json::Bool(result.recovered))
        .with("edits", Json::Array(edits))
        .with("tree", tree)
        .with("ast", ast)
        .with("attempts", Json::uint(result.attempts))
        .with(
            "diagnostics",
            diagnostics_json(&result.diagnostics),
        )
        .with(
            "failure",
            result
                .failure
                .as_ref()
                .map(|info| failure_json(grammar, info))
                .unwrap_or(Json::Null),
        )
}

/// Runs the full analysis pipeline.
pub fn analyze(grammar_src: &str, input: &str, options: AnalyzeOptions) -> AnalysisReport {
    let total_start = Instant::now();
    let mut summary = Summary::default();
    let grammar_start = Instant::now();
    let (grammar_opt, grammar_diagnostics) = Grammar::parse_with_diagnostics(grammar_src);
    let grammar_ms = ms(grammar_start);
    let Some(grammar) = grammar_opt else {
        summary.total_ms = ms(total_start);
        let response = Json::object()
            .with("ok", Json::Bool(false))
            .with("phase", Json::string("grammar"))
            .with("grammar", Json::Null)
            .with("diagnostics", diagnostics_json(&grammar_diagnostics))
            .with("input", Json::Null)
            .with("earley", Json::Null)
            .with("lalr", Json::Null)
            .with("ast", Json::Null)
            .with("recovery", Json::Null)
            .with(
                "timings",
                Json::object()
                    .with("grammar_ms", Json::number(grammar_ms))
                    .with("total_ms", Json::number(summary.total_ms)),
            );
        return AnalysisReport {
            json: response,
            summary,
        };
    };
    let grammar_has_errors = grammar_diagnostics.iter().any(Diagnostic::is_error);
    summary.grammar_ok = !grammar_has_errors;

    let lex_start = Instant::now();
    let lexed = grammar.tokenize(input);
    let lex_ms = ms(lex_start);
    summary.tokens = lexed.tokens.len();
    summary.lex_errors = lexed.errors.len();
    summary.grammar_ok = summary.grammar_ok && !lexed.has_errors();

    let earley_start = Instant::now();
    let earley_result = earley_parse(&grammar, &lexed.tokens, EarleyLimits::default());
    let earley_ms = ms(earley_start);
    summary.earley_accepted = earley_result.is_ok();
    summary.ambiguous = earley_result
        .as_ref()
        .map(|r| r.ambiguity.ambiguous)
        .unwrap_or(false);

    let lalr_start = Instant::now();
    let lalr = lalr_json(&grammar, &lexed.tokens, options);
    let lalr_ms = ms(lalr_start);
    summary.lalr_built = lalr
        .get("built")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    summary.lalr_clean = lalr
        .get("clean")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    summary.lalr_accepted = lalr
        .get("parse")
        .and_then(|p| p.get("accepted"))
        .and_then(Json::as_bool)
        .unwrap_or(false);
    summary.unresolved_conflicts = lalr
        .get("unresolved_conflicts")
        .and_then(Json::as_usize)
        .unwrap_or(0);

    let ast_start = Instant::now();
    let ast = match &earley_result {
        Ok(result) => ast_json(&grammar, &lexed.tokens, &result.tree, "earley-first-derivation"),
        Err(_) => Json::object()
            .with("available", Json::Bool(false))
            .with("strategy", Json::string("earley-first-derivation"))
            .with("tree", Json::Null)
            .with("node_count", Json::uint(0))
            .with("depth", Json::uint(0))
            .with("leaf_count", Json::uint(0))
            .with("round_trip", Json::Bool(false))
            .with("reconstructed", Json::string(""))
            .with("error", Json::string("no Earley parse")),
    };
    let recovery = if options.include_recovery && !summary.earley_accepted {
        recovery_json(&grammar, &lexed.tokens, true)
    } else {
        recovery_json(&grammar, &lexed.tokens, false)
    };
    summary.recovered = recovery
        .get("recovered")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let ast_ms = ms(ast_start);
    let total_ms = ms(total_start);
    summary.total_ms = total_ms;

    let response = Json::object()
        .with("ok", Json::Bool(summary.grammar_ok))
        .with("phase", Json::string("analysis"))
        .with("grammar", grammar_json(&grammar, &grammar_diagnostics))
        .with(
            "input",
            Json::object()
                .with("bytes", Json::uint(input.len()))
                .with("truncated", Json::Bool(lexed.truncated))
                .with("token_count", Json::uint(lexed.tokens.len()))
                .with("tokens", tokens_json(&grammar, &lexed.tokens))
                .with("errors", diagnostics_json(&lexed.errors)),
        )
        .with("earley", earley_json(&grammar, &lexed.tokens, &earley_result))
        .with("lalr", lalr)
        .with("ast", ast)
        .with("recovery", recovery)
        .with(
            "timings",
            Json::object()
                .with("grammar_ms", Json::number(grammar_ms))
                .with("lex_ms", Json::number(lex_ms))
                .with("earley_ms", Json::number(earley_ms))
                .with("lalr_ms", Json::number(lalr_ms))
                .with("ast_ms", Json::number(ast_ms))
                .with("total_ms", Json::number(total_ms))
                .with("elapsed_ns", Json::uint(elapsed(total_start).as_nanos() as usize)),
        )
        .with("summary", summary.to_json());
    AnalysisReport {
        json: response,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALC: &str = r#"
        %token NUMBER /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %ignore WS / +/
        %left PLUS
        %left STAR
        expr : expr PLUS expr => node("add", $1, text($2), $3)
             | expr STAR expr => node("mul", $1, text($2), $3)
             | NUMBER => node("num", text($1))
             ;
    "#;

    #[test]
    fn analyzes_grammar_input_and_all_views() {
        let report = analyze(CALC, "1 + 2 * 3", AnalyzeOptions::default());
        let j = report.json;
        assert_eq!(j.get("ok").unwrap().as_bool(), Some(true));
        assert_eq!(
            j.get("earley").unwrap().get("accepted").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            j.get("lalr").unwrap().get("built").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            j.get("lalr").unwrap().get("clean").unwrap().as_bool(),
            Some(true)
        );
        assert_eq!(
            j.get("lalr")
                .unwrap()
                .get("parse")
                .unwrap()
                .get("accepted")
                .unwrap()
                .as_bool(),
            Some(true)
        );
        assert_eq!(j.get("ast").unwrap().get("available").unwrap().as_bool(), Some(true));
        assert_eq!(
            j.get("ast").unwrap().get("round_trip").unwrap().as_bool(),
            Some(true)
        );
        assert!(report.summary.earley_accepted);
        assert!(report.summary.lalr_accepted);
    }

    #[test]
    fn grammar_errors_stop_early_with_diagnostics() {
        let report = analyze("%token A /[", "@@@", AnalyzeOptions::default());
        let j = report.json;
        assert_eq!(j.get("ok").unwrap().as_bool(), Some(false));
        assert_eq!(j.get("phase").unwrap().as_str(), Some("grammar"));
        assert!(j
            .get("diagnostics")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d.get("severity").unwrap().as_str() == Some("error")));
    }

    #[test]
    fn malformed_input_is_rejected_and_recovery_runs() {
        let report = analyze(CALC, "1 + + 2", AnalyzeOptions::default());
        let j = report.json;
        assert_eq!(j.get("ok").unwrap().as_bool(), Some(true));
        assert_eq!(
            j.get("earley").unwrap().get("accepted").unwrap().as_bool(),
            Some(false)
        );
        let recovery = j.get("recovery").unwrap();
        assert_eq!(recovery.get("attempted").unwrap().as_bool(), Some(true));
        assert!(recovery.get("edits").unwrap().as_array().unwrap().len() >= 1);
    }

    #[test]
    fn ambiguous_grammar_has_real_witness() {
        let source = "%token ID /[a-z]+/\n%token COMMA \",\"\n%ignore WS / +/\ns : s COMMA s | ID ;";
        let report = analyze(source, "a, b, c", AnalyzeOptions::default());
        let ambiguity = report
            .json
            .get("earley")
            .unwrap()
            .get("ambiguity")
            .unwrap()
            .clone();
        assert_eq!(ambiguity.get("ambiguous").unwrap().as_bool(), Some(true));
        let witness = ambiguity.get("witness").unwrap();
        assert!(witness.get("first").is_some());
        assert!(witness.get("second").is_some());
        assert_ne!(witness.get("first"), witness.get("second"));
        assert!(!report.summary.lalr_clean);
    }

    #[test]
    fn report_is_deterministic_without_timings() {
        let a = analyze(CALC, "1 + 2 * 3", AnalyzeOptions::default()).json;
        let b = analyze(CALC, "1 + 2 * 3", AnalyzeOptions::default()).json;
        assert_eq!(without_timings(&a), without_timings(&b));
    }

    fn without_timings(value: &Json) -> Json {
        match value {
            Json::Object(items) => Json::Object(
                items
                    .iter()
                    .filter(|(key, _)| key != "timings" && key != "elapsed_ns" && key != "total_ms")
                    .map(|(key, value)| (key.clone(), without_timings(value)))
                    .collect(),
            ),
            Json::Array(items) => Json::Array(items.iter().map(without_timings).collect()),
            other => other.clone(),
        }
    }
}

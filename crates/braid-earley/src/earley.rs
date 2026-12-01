//! Earley chart parser with concrete derivations.
//!
//! The implementation is the classic predictor/scanner/completer loop with two
//! soundness additions:
//!
//! - nullable nonterminals are consumed immediately when an item starts
//!   expecting them at the same position;
//! - states are deduplicated by production, dot, origin and concrete children,
//!   which terminates on left-recursive and cyclic grammars while preserving
//!   distinct derivations.
//!
//! Every bound is explicit. Exceeding a bound returns an error instead of
//! silently producing a partial forest.

use braid_grammar::{Grammar, ParseNode, Span, Symbol, Token};
use crate::forest::{
    AmbiguityReport, Child, ChildKey, Completions, Derivation, MaterializeLimits, analyze,
    patch_tokens,
};
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::rc::Rc;

/// Resource limits for one Earley parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarleyLimits {
    pub max_tokens: usize,
    pub max_states: usize,
    pub max_states_per_set: usize,
    pub max_alternatives: usize,
    pub max_tree_nodes: usize,
    pub max_tree_depth: usize,
}

impl Default for EarleyLimits {
    fn default() -> Self {
        Self {
            max_tokens: 16_384,
            max_states: 200_000,
            max_states_per_set: 20_000,
            max_alternatives: 20_000,
            max_tree_nodes: 400_000,
            max_tree_depth: 1024,
        }
    }
}

impl EarleyLimits {
    pub fn small() -> Self {
        Self {
            max_tokens: 512,
            max_states: 5_000,
            max_states_per_set: 1_000,
            max_alternatives: 500,
            max_tree_nodes: 10_000,
            max_tree_depth: 256,
        }
    }

    fn materialize(self) -> MaterializeLimits {
        MaterializeLimits {
            max_nodes: self.max_tree_nodes,
            max_depth: self.max_tree_depth,
        }
    }
}

/// What resource limit was hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    Tokens,
    States,
    SetStates,
    Alternatives,
    TreeNodes,
    TreeDepth,
}

impl LimitKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            LimitKind::Tokens => "token limit",
            LimitKind::States => "chart state limit",
            LimitKind::SetStates => "per-set state limit",
            LimitKind::Alternatives => "derivation alternative limit",
            LimitKind::TreeNodes => "parse tree node limit",
            LimitKind::TreeDepth => "parse tree nesting limit",
        }
    }
}

/// A parse failure with the information an editor needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureInfo {
    /// Number of tokens successfully consumed on the furthest path.
    pub furthest: usize,
    /// Terminal indices that could legally appear next.
    pub expected_terminals: Vec<usize>,
    /// Nonterminal indices that were being awaited.
    pub expected_nonterminals: Vec<usize>,
    /// Whether the furthest point is the end of the input.
    pub at_end: bool,
}

impl FailureInfo {
    pub fn describe(&self, grammar: &Grammar) -> String {
        let expected: Vec<String> = self
            .expected_terminals
            .iter()
            .take(16)
            .map(|t| grammar.terminal_name(*t).to_string())
            .collect();
        let suffix = if self.expected_terminals.len() > 16 {
            format!(" (+{} more)", self.expected_terminals.len() - 16)
        } else {
            String::new()
        };
        if expected.is_empty() {
            format!(
                "no parse after {} tokens{}",
                self.furthest,
                if self.at_end { " (at end of input)" } else { "" }
            )
        } else {
            format!(
                "no parse after {} tokens{}; expected one of: {}{}",
                self.furthest,
                if self.at_end { " (at end of input)" } else { "" },
                expected.join(", "),
                suffix
            )
        }
    }
}

/// Earley errors are structured; none of them is a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EarleyError {
    NoParse(FailureInfo),
    Limit {
        kind: LimitKind,
        at: usize,
        states: usize,
    },
    InvalidToken {
        index: usize,
        terminal: usize,
    },
    Materialize(String),
}

impl fmt::Display for EarleyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EarleyError::NoParse(info) => write!(
                f,
                "no parse after {} tokens ({} expected terminals)",
                info.furthest,
                info.expected_terminals.len()
            ),
            EarleyError::Limit { kind, at, states } => write!(
                f,
                "{} exceeded at token {} ({} chart states)",
                kind.as_str(),
                at,
                states
            ),
            EarleyError::InvalidToken { index, terminal } => write!(
                f,
                "token {} refers to unknown terminal {}",
                index, terminal
            ),
            EarleyError::Materialize(message) => write!(f, "tree materialization failed: {message}"),
        }
    }
}

impl std::error::Error for EarleyError {}

/// Counters from one parse, useful in the Studio and benchmarks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarleyStats {
    pub states: usize,
    pub sets: usize,
    pub max_set_states: usize,
    pub derivations: usize,
    pub completion_spans: usize,
    pub ambiguous_nodes: usize,
}

/// A successful parse: one concrete tree plus the ambiguity report.
#[derive(Clone, Debug)]
pub struct EarleyResult {
    pub tree: ParseNode,
    pub ambiguity: AmbiguityReport,
    pub stats: EarleyStats,
}

impl EarleyResult {
    pub fn accepted(&self) -> bool {
        true
    }
}

#[derive(Clone)]
struct State {
    production: usize,
    dot: usize,
    origin: usize,
    children: Vec<Child>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct StateKey {
    production: usize,
    dot: usize,
    origin: usize,
    children: Vec<ChildKey>,
}

#[derive(Default)]
struct ChartSet {
    states: Vec<State>,
    index: HashMap<StateKey, usize>,
    /// State ids in this set that expect a given nonterminal at this position.
    waiting: HashMap<usize, Vec<usize>>,
}

impl ChartSet {
    fn new() -> Self {
        Self::default()
    }
}

fn add_state(
    set: &mut ChartSet,
    grammar: &Grammar,
    production: usize,
    dot: usize,
    origin: usize,
    children: Vec<Child>,
    total: &mut usize,
    limits: &EarleyLimits,
    at: usize,
) -> Result<(), EarleyError> {
    let key = StateKey {
        production,
        dot,
        origin,
        children: children.iter().map(Child::key).collect(),
    };
    if set.index.contains_key(&key) {
        return Ok(());
    }
    if set.states.len() >= limits.max_states_per_set {
        return Err(EarleyError::Limit {
            kind: LimitKind::SetStates,
            at,
            states: *total,
        });
    }
    if *total >= limits.max_states {
        return Err(EarleyError::Limit {
            kind: LimitKind::States,
            at,
            states: *total,
        });
    }
    let id = set.states.len();
    set.index.insert(key, id);
    if let Some(p) = grammar.production(production) {
        if let Some(Symbol::Nonterminal(nt)) = p.rhs.get(dot) {
            set.waiting.entry(*nt).or_default().push(id);
        }
    }
    set.states.push(State {
        production,
        dot,
        origin,
        children,
    });
    *total += 1;
    Ok(())
}

fn advance_with(
    set: &mut ChartSet,
    grammar: &Grammar,
    waiter: &State,
    child: Rc<Derivation>,
    total: &mut usize,
    limits: &EarleyLimits,
    at: usize,
) -> Result<(), EarleyError> {
    let mut children = waiter.children.clone();
    children.push(Child::Node(child));
    add_state(
        set,
        grammar,
        waiter.production,
        waiter.dot + 1,
        waiter.origin,
        children,
        total,
        limits,
        at,
    )
}

/// Runs the Earley parser.
pub fn parse(
    grammar: &Grammar,
    tokens: &[Token],
    limits: EarleyLimits,
) -> Result<EarleyResult, EarleyError> {
    if tokens.len() > limits.max_tokens {
        return Err(EarleyError::Limit {
            kind: LimitKind::Tokens,
            at: 0,
            states: 0,
        });
    }
    for (index, token) in tokens.iter().enumerate() {
        if token.terminal >= grammar.terminals.len() {
            return Err(EarleyError::InvalidToken {
                index,
                terminal: token.terminal,
            });
        }
    }
    let n = tokens.len();
    let nullable = grammar.nullable_nonterminals();
    let mut chart: Vec<ChartSet> = (0..=n).map(|_| ChartSet::new()).collect();
    let mut total = 0usize;
    let mut completions: Completions = Completions::new();
    let mut roots: Vec<Rc<Derivation>> = Vec::new();
    let mut derivation_count = 0usize;
    let mut max_set_states = 0usize;
    let mut forest_truncated = false;
    let mut extra_derivations = false;
    let mut depth_blocked = false;
    let mut alternatives_blocked = false;

    for &pid in grammar.productions_for(grammar.start) {
        add_state(
            &mut chart[0],
            grammar,
            pid,
            0,
            0,
            Vec::new(),
            &mut total,
            &limits,
            0,
        )?;
    }

    let mut last_nonempty = 0usize;
    for i in 0..=n {
        if chart[i].states.is_empty() {
            if i > 0 {
                break;
            }
            continue;
        }
        last_nonempty = i;
        let mut cursor = 0usize;
        while cursor < chart[i].states.len() {
            let state = chart[i].states[cursor].clone();
            cursor += 1;
            max_set_states = max_set_states.max(chart[i].states.len());
            let Some(production) = grammar.production(state.production) else {
                continue;
            };
            if state.dot < production.rhs.len() {
                match production.rhs[state.dot] {
                    Symbol::Terminal(terminal) => {
                        if i < n && tokens[i].terminal == terminal {
                            let mut children = state.children.clone();
                            children.push(Child::Token(i));
                            add_state(
                                &mut chart[i + 1],
                                grammar,
                                state.production,
                                state.dot + 1,
                                state.origin,
                                children,
                                &mut total,
                                &limits,
                                i + 1,
                            )?;
                        }
                    }
                    Symbol::Nonterminal(nt) => {
                        // Predict every production of the awaited nonterminal.
                        for &pid in grammar.productions_for(nt) {
                            add_state(
                                &mut chart[i],
                                grammar,
                                pid,
                                0,
                                i,
                                Vec::new(),
                                &mut total,
                                &limits,
                                i,
                            )?;
                        }
                        // Consume zero-width derivations already available at
                        // this position. Non-empty completions will be handled
                        // by the completer when they are discovered.
                        let zero_width: Vec<Rc<Derivation>> = completions
                            .get(&(nt, i, i))
                            .cloned()
                            .unwrap_or_default();
                        for derived in zero_width {
                            advance_with(
                                &mut chart[i],
                                grammar,
                                &state,
                                derived,
                                &mut total,
                                &limits,
                                i,
                            )?;
                        }
                    }
                }
            } else {
                let child_depth = state
                    .children
                    .iter()
                    .map(Child::depth)
                    .max()
                    .unwrap_or(0);
                let depth = child_depth.saturating_add(1);
                if depth as usize > limits.max_tree_depth {
                    // Skip this derivation rather than overflowing the stack or
                    // materialization budget. If no root survives, the caller
                    // receives a structured limit error below.
                    forest_truncated = true;
                    extra_derivations = true;
                    depth_blocked = true;
                    continue;
                }
                let key = (production.lhs, state.origin, i);
                let unary_child = if state.children.len() == 1 {
                    match &state.children[0] {
                        Child::Node(node)
                            if node.start == state.origin && node.end == i =>
                        {
                            Some(node.clone())
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let mut unary_path = unary_child
                    .as_ref()
                    .map(|n| n.unary_path.clone())
                    .unwrap_or_default();
                let cycle_detected = unary_child
                    .as_ref()
                    .map(|n| {
                        n.lhs == production.lhs || n.unary_path.contains(&production.lhs)
                    })
                    .unwrap_or(false);
                if let Some(n) = &unary_child {
                    unary_path.push(n.lhs);
                }
                let existing_alternatives = completions.get(&key).map(Vec::len).unwrap_or(0);
                if cycle_detected && existing_alternatives >= 2 {
                    // A unit cycle would generate derivations forever. Keep two
                    // alternatives (enough for a real witness) and report that
                    // the forest is truncated.
                    forest_truncated = true;
                    extra_derivations = true;
                    continue;
                }
                let derived = Rc::new(Derivation {
                    production: state.production,
                    lhs: production.lhs,
                    start: state.origin,
                    end: i,
                    children: state.children,
                    depth,
                    unary_path,
                });
                derivation_count += 1;

                let alts = completions.entry(key).or_default();
                let is_new = !alts.iter().any(|a| a.same_alternative(&derived));
                if is_new {
                    if alts.len() >= limits.max_alternatives {
                        forest_truncated = true;
                        extra_derivations = true;
                        alternatives_blocked = true;
                        continue;
                    }
                    alts.push(derived.clone());
                }
                if production.lhs == grammar.start
                    && state.origin == 0
                    && i == n
                    && is_new
                {
                    roots.push(derived.clone());
                }

                // Advance every state that started at `origin` and expects
                // this nonterminal.
                let waiter_ids: Vec<usize> = chart[state.origin]
                    .waiting
                    .get(&production.lhs)
                    .cloned()
                    .unwrap_or_default();
                let mut waiters = Vec::with_capacity(waiter_ids.len());
                for wid in waiter_ids {
                    if let Some(w) = chart[state.origin].states.get(wid) {
                        waiters.push(w.clone());
                    }
                }
                for waiter in waiters {
                    advance_with(
                        &mut chart[i],
                        grammar,
                        &waiter,
                        derived.clone(),
                        &mut total,
                        &limits,
                        i,
                    )?;
                }
            }
        }
    }

    let sets = chart
        .iter()
        .filter(|set| !set.states.is_empty())
        .count()
        .max(1);
    let stats = EarleyStats {
        states: total,
        sets,
        max_set_states,
        derivations: derivation_count,
        completion_spans: completions.len(),
        ambiguous_nodes: completions.values().filter(|alts| alts.len() > 1).count(),
    };

    if roots.is_empty() {
        if depth_blocked {
            return Err(EarleyError::Limit {
                kind: LimitKind::TreeDepth,
                at: last_nonempty,
                states: total,
            });
        }
        if alternatives_blocked {
            return Err(EarleyError::Limit {
                kind: LimitKind::Alternatives,
                at: last_nonempty,
                states: total,
            });
        }
        let info = failure_info(grammar, &chart, n, last_nonempty, &nullable);
        return Err(EarleyError::NoParse(info));
    }

    let mut tree = roots[0]
        .materialize(limits.materialize())
        .map_err(|e| EarleyError::Materialize(e.as_str().to_string()))?;
    patch_tree(&mut tree, grammar, tokens);
    let mut ambiguity = analyze(&completions, &roots, limits.materialize());
    if forest_truncated {
        ambiguity.truncated = true;
        if extra_derivations {
            // A skipped derivation is a real alternative, so the grammar is
            // ambiguous even if the retained alternatives do not show it.
            ambiguity.ambiguous = true;
            ambiguity.ambiguous_nodes = ambiguity.ambiguous_nodes.max(1);
        }
        let extra = "one or more derivations were not explored because of a cycle or limit";
        ambiguity.note = Some(match ambiguity.note.take() {
            Some(note) => format!("{note}; {extra}"),
            None => extra.to_string(),
        });
    }
    if let Some(witness) = &mut ambiguity.witness {
        patch_tree(&mut witness.first, grammar, tokens);
        patch_tree(&mut witness.second, grammar, tokens);
        let mut positions: Vec<usize> = tokens.iter().map(|t| t.span.start).collect();
        positions.push(tokens.last().map(|t| t.span.end).unwrap_or(0));
        let spans: Vec<Span> = tokens.iter().map(|t| t.span).collect();
        let span_start = positions
            .get(witness.span.start)
            .copied()
            .unwrap_or(0);
        let span_end = if witness.span.end > witness.span.start {
            spans
                .get(witness.span.end.saturating_sub(1))
                .map(|s| s.end)
                .unwrap_or(span_start)
        } else {
            span_start
        };
        witness.span = Span::new(span_start, span_end);
    }

    Ok(EarleyResult {
        tree,
        ambiguity,
        stats,
    })
}

/// Recognizes a token stream without requiring a tree in the caller's code.
///
/// The chart is still built in full, so ambiguity and limit information remain
/// exact.
pub fn accepts(
    grammar: &Grammar,
    tokens: &[Token],
    limits: EarleyLimits,
) -> Result<bool, EarleyError> {
    match parse(grammar, tokens, limits) {
        Ok(_) => Ok(true),
        Err(EarleyError::NoParse(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn patch_tree(node: &mut ParseNode, _grammar: &Grammar, tokens: &[Token]) {
    let terminals: Vec<usize> = tokens.iter().map(|t| t.terminal).collect();
    let spans: Vec<Span> = tokens.iter().map(|t| t.span).collect();
    let mut positions: Vec<usize> = tokens.iter().map(|t| t.span.start).collect();
    positions.push(tokens.last().map(|t| t.span.end).unwrap_or(0));
    patch_tokens(node, &terminals, &spans, &positions);
}

fn failure_info(
    grammar: &Grammar,
    chart: &[ChartSet],
    n: usize,
    farthest: usize,
    nullable: &[bool],
) -> FailureInfo {
    let first = grammar.first_sets(nullable);
    let mut expected_terminals = BTreeSet::new();
    let mut expected_nonterminals = BTreeSet::new();
    if let Some(set) = chart.get(farthest) {
        for state in &set.states {
            let Some(production) = grammar.production(state.production) else {
                continue;
            };
            for sym in production.rhs.iter().skip(state.dot) {
                match sym {
                    Symbol::Terminal(t) => {
                        expected_terminals.insert(*t);
                        break;
                    }
                    Symbol::Nonterminal(nt) => {
                        expected_nonterminals.insert(*nt);
                        if let Some(set) = first.get(*nt) {
                            expected_terminals.extend(set.iter().copied());
                        }
                        if !nullable.get(*nt).copied().unwrap_or(false) {
                            break;
                        }
                    }
                }
            }
        }
    }
    // At the very end, the only legal continuation may be end-of-input.
    FailureInfo {
        furthest: farthest,
        expected_terminals: expected_terminals.into_iter().collect(),
        expected_nonterminals: expected_nonterminals.into_iter().collect(),
        at_end: farthest == n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use braid_grammar::Grammar;

    fn grammar(src: &str) -> Grammar {
        Grammar::parse(src).unwrap_or_else(|d| panic!("{d:#?}"))
    }

    fn tokens(g: &Grammar, input: &str) -> Vec<Token> {
        let r = g.tokenize(input);
        assert!(r.ok(), "{:?}", r.errors);
        r.tokens
    }

    fn count_leaves(node: &ParseNode) -> usize {
        match node {
            ParseNode::Token { .. } => 1,
            ParseNode::Branch { children, .. } => children.iter().map(count_leaves).sum(),
        }
    }

    fn render(node: &ParseNode) -> String {
        format!("{node:?}")
    }

    const AMBIGUOUS: &str = r#"
        %token N /[0-9]+/
        %token PLUS "+"
        %ignore WS / +/
        e : e PLUS e | N ;
    "#;

    #[test]
    fn parses_simple_expression() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 5);
        assert!(result.ambiguity.ambiguous);
        assert!(result.stats.states > 0);
        assert_eq!(result.stats.ambiguous_nodes, result.ambiguity.ambiguous_nodes);
    }

    #[test]
    fn ambiguity_witnesses_are_real_and_distinct() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        let witness = result.ambiguity.witness.expect("witness");
        assert!(witness.full);
        assert_ne!(render(&witness.first), render(&witness.second));
        assert_eq!(count_leaves(&witness.first), 5);
        assert_eq!(count_leaves(&witness.second), 5);
        let mut a = Vec::new();
        let mut b = Vec::new();
        witness.first.token_indices(&mut a);
        witness.second.token_indices(&mut b);
        assert_eq!(a, b);
        assert_eq!(witness.first.span(), Span::new(0, toks.last().unwrap().span.end));
        assert_eq!(witness.span, Span::new(0, 9));
    }

    #[test]
    fn unambiguous_input_has_no_witness() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert!(!result.ambiguity.ambiguous);
        assert!(result.ambiguity.witness.is_none());
        assert_eq!(count_leaves(&result.tree), 1);
    }

    #[test]
    fn left_recursion_terminates() {
        let g = grammar(
            "%token N /[0-9]/\n%token PLUS \"+\"\n%ignore WS / +/\ne : e PLUS n | n ;\nn : N ;",
        );
        let toks = tokens(&g, "1 + 2 + 3 + 4");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 7);
        assert!(!result.ambiguity.ambiguous);
    }

    #[test]
    fn cyclic_and_nullable_grammars_terminate() {
        let g = grammar("s : s | \"a\" ;");
        let toks = tokens(&g, "a");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 1);

        let g = grammar("s : a \"x\" ;\na : | a ;");
        let toks = tokens(&g, "x");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 1);

        let g = grammar("s : | s ;");
        let result = parse(&g, &[], EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 0);
    }

    #[test]
    fn branch_spans_end_at_the_last_token_not_the_next_token() {
        let g = grammar("%token A \"a\"\n%ignore WS / +/\ne : t ;\nt : A ;");
        let toks = tokens(&g, "a   ");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(result.tree.span(), Span::new(0, 1));
        match &result.tree {
            ParseNode::Branch { children, .. } => {
                assert_eq!(children[0].span(), Span::new(0, 1));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn token_leaves_are_patched_with_terminal_ids_and_spans() {
        let g = grammar("%token N /[0-9]+/\ns : N ;");
        let toks = tokens(&g, "123");
        let result = parse(&g, &toks, EarleyLimits::default()).unwrap();
        match result.tree {
            ParseNode::Branch { children, .. } => match &children[0] {
                ParseNode::Token { terminal, index, span } => {
                    assert_eq!(*terminal, 0);
                    assert_eq!(*index, 0);
                    assert_eq!(*span, Span::new(0, 3));
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn failures_report_furthest_expected_terminals() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1 +");
        match parse(&g, &toks, EarleyLimits::default()) {
            Err(EarleyError::NoParse(info)) => {
                assert_eq!(info.furthest, 2);
                assert!(info.at_end);
                assert!(info.expected_terminals.contains(&0));
                assert!(info.describe(&g).contains("no parse"));
            }
            other => panic!("expected failure, got {other:?}"),
        }

        let toks = tokens(&g, "1 2");
        match parse(&g, &toks, EarleyLimits::default()) {
            Err(EarleyError::NoParse(info)) => {
                assert!(!info.at_end);
                assert_eq!(info.furthest, 1);
            }
            other => panic!("expected failure, got {other:?}"),
        }
    }

    #[test]
    fn limits_are_structured_errors() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3 + 4 + 5 + 6");
        let limits = EarleyLimits {
            max_states: 5,
            ..EarleyLimits::default()
        };
        match parse(&g, &toks, limits) {
            Err(EarleyError::Limit { kind, .. }) => {
                assert!(matches!(kind, LimitKind::States | LimitKind::SetStates));
            }
            other => panic!("expected limit, got {other:?}"),
        }

        let limits = EarleyLimits {
            max_tokens: 2,
            ..EarleyLimits::default()
        };
        assert!(matches!(
            parse(&g, &toks, limits),
            Err(EarleyError::Limit {
                kind: LimitKind::Tokens,
                ..
            })
        ));
    }

    #[test]
    fn invalid_tokens_are_rejected_without_panic() {
        let g = grammar("s : \"a\" ;");
        let bad = vec![Token::new(99, "x", Span::new(0, 1))];
        assert!(matches!(
            parse(&g, &bad, EarleyLimits::default()),
            Err(EarleyError::InvalidToken { .. })
        ));
    }

    #[test]
    fn deterministic_repeated_parses() {
        let g = grammar(AMBIGUOUS);
        let toks = tokens(&g, "1 + 2 + 3");
        let a = parse(&g, &toks, EarleyLimits::default()).unwrap();
        let b = parse(&g, &toks, EarleyLimits::default()).unwrap();
        assert_eq!(a.tree, b.tree);
        assert_eq!(a.stats, b.stats);
        assert_eq!(a.ambiguity.ambiguous_nodes, b.ambiguity.ambiguous_nodes);
    }

    #[test]
    fn accepts_maps_no_parse_to_false() {
        let g = grammar("s : \"a\" ;");
        assert!(accepts(&g, &tokens(&g, "a"), EarleyLimits::default()).unwrap());
        assert!(!accepts(&g, &tokens(&g, "aa"), EarleyLimits::default()).unwrap());
        let empty: Vec<Token> = vec![];
        assert!(!accepts(&g, &empty, EarleyLimits::default()).unwrap());
    }

    #[test]
    fn nullable_start_accepts_empty_input() {
        let g = grammar("s : | \"a\" ;");
        let result = parse(&g, &[], EarleyLimits::default()).unwrap();
        assert_eq!(count_leaves(&result.tree), 0);
    }

    #[test]
    fn large_nesting_hits_depth_limit_not_stack_overflow() {
        let g = grammar("%token L \"(\"\n%token R \")\"\ns : L s R | ;");
        let input = "(".repeat(1500) + &")".repeat(1500);
        let toks = tokens(&g, &input);
        let limits = EarleyLimits {
            max_tree_depth: 64,
            ..EarleyLimits::default()
        };
        assert!(matches!(
            parse(&g, &toks, limits),
            Err(EarleyError::Limit {
                kind: LimitKind::TreeDepth,
                ..
            })
        ));
    }
}

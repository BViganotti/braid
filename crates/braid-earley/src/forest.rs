//! Derivation forest and ambiguity witnesses.
//!
//! Earley states carry concrete children. A completed state becomes an
//! interned [`Derivation`]. Multiple derivations for the same
//! `(nonterminal, start, end)` are kept in the completion map, which is the
//! packed parse forest. The forest is enumerated rather than packed behind
//! shared prefix nodes: that keeps witnesses and deterministic ordering simple
//! while resource limits keep it bounded.

use braid_grammar::{Grammar, ParseNode, Span};
use std::collections::BTreeMap;
use std::rc::Rc;

/// One child of a derivation: a token index or a completed subtree.
#[derive(Clone, Debug)]
pub enum Child {
    Token(usize),
    Node(Rc<Derivation>),
}

impl Child {
    pub(crate) fn depth(&self) -> u32 {
        match self {
            Child::Token(_) => 0,
            Child::Node(d) => d.depth,
        }
    }

    pub(crate) fn key(&self) -> ChildKey {
        match self {
            Child::Token(i) => ChildKey::Token(*i),
            Child::Node(d) => ChildKey::Node(Rc::as_ptr(d) as usize),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ChildKey {
    Token(usize),
    Node(usize),
}

/// A complete derivation of one nonterminal over one token span.
#[derive(Debug)]
pub struct Derivation {
    pub production: usize,
    pub lhs: usize,
    pub start: usize,
    pub end: usize,
    pub children: Vec<Child>,
    /// Height of the derivation, used to bound recursive materialization and
    /// destruction. Tokens have depth zero.
    pub depth: u32,
    /// Nonterminals on the same-span unary-production chain below this node.
    /// Used to detect and bound cyclic unit derivations without pretending the
    /// grammar is unambiguous.
    pub unary_path: Vec<usize>,
}

impl Derivation {
    pub fn span(&self) -> Span {
        Span::new(self.start, self.end)
    }

    pub fn child_count(&self) -> usize {
        self.children.len()
    }

    /// Structural equality of two alternatives in the forest.
    pub(crate) fn same_alternative(&self, other: &Derivation) -> bool {
        self.production == other.production
            && self.start == other.start
            && self.end == other.end
            && self.children.len() == other.children.len()
            && self
                .children
                .iter()
                .zip(other.children.iter())
                .all(|(a, b)| match (a, b) {
                    (Child::Token(x), Child::Token(y)) => x == y,
                    (Child::Node(x), Child::Node(y)) => Rc::ptr_eq(x, y),
                    _ => false,
                })
    }

    /// Materializes this derivation into an owned concrete tree.
    pub fn materialize(&self, limits: MaterializeLimits) -> Result<ParseNode, MaterializeError> {
        let mut budget = limits.max_nodes;
        self.materialize_into(0, limits.max_depth, &mut budget)
    }

    pub(crate) fn materialize_into(
        &self,
        depth: usize,
        max_depth: usize,
        budget: &mut usize,
    ) -> Result<ParseNode, MaterializeError> {
        if depth > max_depth {
            return Err(MaterializeError::TooDeep);
        }
        if *budget == 0 {
            return Err(MaterializeError::TooLarge);
        }
        *budget -= 1;
        let mut children = Vec::with_capacity(self.children.len());
        for child in &self.children {
            match child {
                Child::Token(index) => {
                    if *budget == 0 {
                        return Err(MaterializeError::TooLarge);
                    }
                    *budget -= 1;
                    // The span is filled in by the Earley result which owns the
                    // token stream. Forest materialization itself only knows
                    // token indices; `earley::EarleyResult` patches spans.
                    children.push(ParseNode::token(0, *index, Span::empty(0)));
                }
                Child::Node(d) => {
                    children.push(d.materialize_into(depth + 1, max_depth, budget)?);
                }
            }
        }
        Ok(ParseNode::branch(
            self.production,
            self.lhs,
            self.start,
            self.end,
            children,
        ))
    }
}

/// Limits applied while materializing a derivation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterializeLimits {
    pub max_nodes: usize,
    pub max_depth: usize,
}

impl Default for MaterializeLimits {
    fn default() -> Self {
        Self {
            max_nodes: 400_000,
            max_depth: 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterializeError {
    TooLarge,
    TooDeep,
}

impl MaterializeError {
    pub fn as_str(self) -> &'static str {
        match self {
            MaterializeError::TooLarge => "parse tree node limit exceeded",
            MaterializeError::TooDeep => "parse tree nesting limit exceeded",
        }
    }
}

/// The forest completion table keyed by `(nonterminal, start, end)`.
pub type Completions = BTreeMap<(usize, usize, usize), Vec<Rc<Derivation>>>;

/// Two complete parses of one ambiguous span.
#[derive(Clone, Debug)]
pub struct AmbiguityWitness {
    pub nonterminal: usize,
    pub span: Span,
    pub first_production: usize,
    pub second_production: usize,
    pub first: ParseNode,
    pub second: ParseNode,
    /// Whether the witnesses are full start-symbol parses. When the ambiguous
    /// node is not reachable from the chosen root, the witness pair is the
    /// ambiguous subtree itself.
    pub full: bool,
}

/// Result of scanning the forest for ambiguity.
#[derive(Clone, Debug)]
pub struct AmbiguityReport {
    pub ambiguous: bool,
    pub ambiguous_nodes: usize,
    pub witness: Option<AmbiguityWitness>,
    /// True when a derivation was intentionally not explored because of a
    /// cycle, alternative cap or depth cap. Ambiguity results are then partial
    /// and the UI must say so.
    pub truncated: bool,
    pub note: Option<String>,
}

impl AmbiguityReport {
    pub fn none() -> Self {
        Self {
            ambiguous: false,
            ambiguous_nodes: 0,
            witness: None,
            truncated: false,
            note: None,
        }
    }
}

/// Scans a forest for ambiguous spans and builds one witness pair.
pub(crate) fn analyze(
    completions: &Completions,
    roots: &[Rc<Derivation>],
    limits: MaterializeLimits,
) -> AmbiguityReport {
    let mut keys: Vec<(usize, usize, usize)> = completions
        .iter()
        .filter(|(_, alts)| alts.len() > 1)
        .map(|(k, _)| *k)
        .collect();
    if keys.is_empty() {
        return AmbiguityReport::none();
    }
    keys.sort_by_key(|(nt, start, end)| (*start, *end, *nt));
    let ambiguous_nodes = keys.len();
    let (nt, start, end) = keys[0];
    let Some(alts) = completions.get(&(nt, start, end)) else {
        return AmbiguityReport {
            ambiguous: true,
            ambiguous_nodes,
            witness: None,
            truncated: false,
            note: Some("ambiguous span disappeared from the forest".into()),
        };
    };
    if alts.len() < 2 {
        return AmbiguityReport {
            ambiguous: true,
            ambiguous_nodes,
            witness: None,
            truncated: false,
            note: Some("ambiguous span has fewer than two alternatives".into()),
        };
    }
    let first_alt = alts[0].clone();
    let second_alt = alts[1].clone();
    let key = (nt, start, end);

    let containing_root = roots
        .iter()
        .find(|root| contains_span(root, key, 0, limits.max_depth));
    let (first, second, full) = match containing_root {
        Some(root) => {
            let mut budget_first = limits.max_nodes;
            let mut budget_second = limits.max_nodes;
            let first = materialize_override(
                root,
                key,
                &first_alt,
                0,
                limits.max_depth,
                &mut budget_first,
            );
            let second = materialize_override(
                root,
                key,
                &second_alt,
                0,
                limits.max_depth,
                &mut budget_second,
            );
            match (first, second) {
                (Some(a), Some(b)) => (a, b, true),
                _ => {
                    return AmbiguityReport {
                        ambiguous: true,
                        ambiguous_nodes,
                        witness: None,
                        truncated: false,
                        note: Some("ambiguous witness exceeded materialization limits".into()),
                    };
                }
            }
        }
        None => {
            let first = first_alt.materialize(limits);
            let second = second_alt.materialize(limits);
            match (first, second) {
                (Ok(a), Ok(b)) => (a, b, false),
                _ => {
                    return AmbiguityReport {
                        ambiguous: true,
                        ambiguous_nodes,
                        witness: None,
                        truncated: false,
                        note: Some("ambiguous subtree exceeded materialization limits".into()),
                    };
                }
            }
        }
    };
    AmbiguityReport {
        ambiguous: true,
        ambiguous_nodes,
        witness: Some(AmbiguityWitness {
            nonterminal: nt,
            span: Span::new(start, end),
            first_production: first_alt.production,
            second_production: second_alt.production,
            first,
            second,
            full,
        }),
        truncated: false,
        note: if full {
            None
        } else {
            Some("witness pair is the ambiguous subtree; it is not reachable from the selected root".into())
        },
    }
}

fn contains_span(d: &Derivation, key: (usize, usize, usize), depth: usize, max: usize) -> bool {
    if depth > max {
        return false;
    }
    if (d.lhs, d.start, d.end) == key {
        return true;
    }
    d.children.iter().any(|child| match child {
        Child::Token(_) => false,
        Child::Node(n) => contains_span(n, key, depth + 1, max),
    })
}

fn materialize_override(
    d: &Derivation,
    key: (usize, usize, usize),
    replacement: &Rc<Derivation>,
    depth: usize,
    max_depth: usize,
    budget: &mut usize,
) -> Option<ParseNode> {
    if depth > max_depth || *budget == 0 {
        return None;
    }
    if (d.lhs, d.start, d.end) == key {
        return replacement
            .materialize_into(depth, max_depth, budget)
            .ok();
    }
    *budget -= 1;
    let mut children = Vec::with_capacity(d.children.len());
    for child in &d.children {
        match child {
            Child::Token(index) => {
                if *budget == 0 {
                    return None;
                }
                *budget -= 1;
                children.push(ParseNode::token(0, *index, Span::empty(0)));
            }
            Child::Node(n) => {
                children.push(materialize_override(
                    n,
                    key,
                    replacement,
                    depth + 1,
                    max_depth,
                    budget,
                )?);
            }
        }
    }
    Some(ParseNode::branch(
        d.production,
        d.lhs,
        d.start,
        d.end,
        children,
    ))
}

/// Replaces token leaves' terminal ids and spans after materialization, and
/// converts branch token ranges into byte ranges using `positions`.
pub(crate) fn patch_tokens(
    node: &mut ParseNode,
    terminals: &[usize],
    spans: &[Span],
    positions: &[usize],
) {
    match node {
        ParseNode::Token { terminal, index, span } => {
            *terminal = terminals.get(*index).copied().unwrap_or(usize::MAX);
            *span = spans.get(*index).copied().unwrap_or_default();
        }
        ParseNode::Branch {
            start,
            end,
            children,
            ..
        } => {
            let token_start = *start;
            let token_end = *end;
            let byte_start = positions
                .get(token_start)
                .copied()
                .or_else(|| spans.last().map(|s| s.end))
                .unwrap_or(0);
            // The branch ends at the end of its last token, not at the start
            // of the next token. This keeps Earley and LALR spans identical
            // and avoids swallowing trailing ignored whitespace.
            let byte_end = if token_end > token_start {
                spans
                    .get(token_end.saturating_sub(1))
                    .map(|s| s.end)
                    .unwrap_or(byte_start)
            } else {
                byte_start
            };
            *start = byte_start;
            *end = byte_end;
            for child in children {
                patch_tokens(child, terminals, spans, positions);
            }
        }
    }
}

/// The grammar's production and nonterminal names for display and tests.
pub fn describe_node(grammar: &Grammar, node: &ParseNode) -> String {
    match node {
        ParseNode::Token { terminal, .. } => grammar.terminal_name(*terminal).to_string(),
        ParseNode::Branch {
            production, lhs, ..
        } => format!(
            "{} (p{})",
            grammar.nonterminal_name(*lhs),
            production
        ),
    }
}

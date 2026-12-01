//! LALR(1) table construction.
//!
//! Braid builds canonical LR(1) item sets with a bounded BFS, then merges
//! states that share an LR(0) kernel. That is the standard LALR construction.
//! Every conflict is retained in the table and reported; resolved precedence
//! conflicts keep both their candidates and their chosen action.

use crate::conflict::{Action, Conflict, ConflictKind, Resolution};
use crate::first::GrammarAnalysis;
use crate::items::{
    Lr1Item, augmented_production, display_item, production_len, production_lhs,
    production_symbol,
};
use braid_grammar::{Assoc, Grammar, Symbol};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;

/// Hard limits for table generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableLimits {
    pub max_canonical_states: usize,
    pub max_items_per_state: usize,
    pub max_cells: usize,
}

impl Default for TableLimits {
    fn default() -> Self {
        Self {
            max_canonical_states: 5_000,
            max_items_per_state: 20_000,
            max_cells: 500_000,
        }
    }
}

impl TableLimits {
    pub fn small() -> Self {
        Self {
            max_canonical_states: 48,
            max_items_per_state: 256,
            max_cells: 8_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    TooManyStates {
        limit: usize,
    },
    TooManyItems {
        state: usize,
        limit: usize,
    },
    TooManyCells {
        states: usize,
        terminals: usize,
        limit: usize,
    },
    Internal(String),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TableError::TooManyStates { limit } => {
                write!(f, "canonical LR(1) state limit {limit} exceeded")
            }
            TableError::TooManyItems { state, limit } => write!(
                f,
                "item limit {limit} exceeded while closing canonical state {state}"
            ),
            TableError::TooManyCells {
                states,
                terminals,
                limit,
            } => write!(
                f,
                "LALR table would need at least {} cells ({states} states x {terminals} terminals), limit {limit}",
                states.saturating_mul(*terminals)
            ),
            TableError::Internal(message) => write!(f, "internal table error: {message}"),
        }
    }
}

impl std::error::Error for TableError {}

/// A merged LALR state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LalrState {
    pub id: usize,
    pub items: Vec<Lr1Item>,
    pub kernel: Vec<Lr1Item>,
    /// Sorted by symbol.
    pub transitions: Vec<(Symbol, usize)>,
}

impl LalrState {
    pub fn item_strings(&self, grammar: &Grammar) -> Vec<String> {
        self.items
            .iter()
            .map(|item| display_item(grammar, *item))
            .collect()
    }

    pub fn kernel_strings(&self, grammar: &Grammar) -> Vec<String> {
        self.kernel
            .iter()
            .map(|item| display_item(grammar, *item))
            .collect()
    }

    pub fn transition_strings(&self, grammar: &Grammar) -> Vec<String> {
        self.transitions
            .iter()
            .map(|(sym, target)| {
                let name = match sym {
                    Symbol::Terminal(t) => grammar.terminal_name(*t).to_string(),
                    Symbol::Nonterminal(n) => grammar.nonterminal_name(*n).to_string(),
                };
                format!("{name} -> state {target}")
            })
            .collect()
    }

    pub fn goto(&self, symbol: Symbol) -> Option<usize> {
        self.transitions
            .iter()
            .find(|(sym, _)| *sym == symbol)
            .map(|(_, target)| *target)
    }
}

/// One ACTION cell. Candidates are kept even when precedence resolves the cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub candidates: Vec<Action>,
    pub resolved: Option<Action>,
    pub conflict: Option<usize>,
}

impl Cell {
    pub fn is_unresolved(&self) -> bool {
        self.candidates.len() > 1 && self.resolved.is_none()
    }
}

/// Table generation counters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableStats {
    pub canonical_states: usize,
    pub states: usize,
    pub items: usize,
    pub transitions: usize,
    pub cells: usize,
    pub conflicts: usize,
    pub unresolved_conflicts: usize,
}

/// A complete LALR(1) table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LalrTable {
    pub states: Vec<LalrState>,
    /// `actions[state][terminal]`; the last column is end-of-input.
    pub actions: Vec<Vec<Cell>>,
    /// `gotos[state][nonterminal]`.
    pub gotos: Vec<Vec<Option<usize>>>,
    pub conflicts: Vec<Conflict>,
    pub stats: TableStats,
    pub augmented_production: usize,
    pub terminal_count: usize,
    pub nonterminal_count: usize,
    pub production_count: usize,
    pub start_nonterminal: usize,
}

impl LalrTable {
    pub fn eof(&self) -> usize {
        self.terminal_count
    }

    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    pub fn action(&self, state: usize, terminal: usize) -> Option<Action> {
        self.actions
            .get(state)
            .and_then(|row| row.get(terminal))
            .and_then(|cell| cell.resolved)
    }

    pub fn cell(&self, state: usize, terminal: usize) -> Option<&Cell> {
        self.actions.get(state).and_then(|row| row.get(terminal))
    }

    pub fn candidates(&self, state: usize, terminal: usize) -> &[Action] {
        self.cell(state, terminal)
            .map(|c| c.candidates.as_slice())
            .unwrap_or(&[])
    }

    pub fn goto(&self, state: usize, nonterminal: usize) -> Option<usize> {
        self.gotos
            .get(state)
            .and_then(|row| row.get(nonterminal))
            .copied()
            .flatten()
    }

    pub fn conflict(&self, state: usize, terminal: usize) -> Option<&Conflict> {
        self.cell(state, terminal)
            .and_then(|cell| cell.conflict)
            .and_then(|index| self.conflicts.get(index))
    }

    pub fn unresolved_conflicts(&self) -> impl Iterator<Item = &Conflict> {
        self.conflicts.iter().filter(|c| c.is_unresolved())
    }

    pub fn unresolved_count(&self) -> usize {
        self.unresolved_conflicts().count()
    }

    /// A table is clean when every populated multi-action cell has a winner.
    pub fn is_clean(&self) -> bool {
        self.unresolved_count() == 0
    }

    pub fn item_strings(&self, state: usize, grammar: &Grammar) -> Vec<String> {
        self.states
            .get(state)
            .map(|s| s.item_strings(grammar))
            .unwrap_or_default()
    }

    pub fn transition_strings(&self, state: usize, grammar: &Grammar) -> Vec<String> {
        self.states
            .get(state)
            .map(|s| s.transition_strings(grammar))
            .unwrap_or_default()
    }

    /// Validates that the table was built for this grammar's shape.
    pub fn matches_grammar(&self, grammar: &Grammar) -> bool {
        self.terminal_count == grammar.terminals.len()
            && self.nonterminal_count == grammar.nonterminals.len()
            && self.production_count == grammar.productions.len()
            && self.start_nonterminal == grammar.start
    }

    pub fn action_summary(&self, state: usize, grammar: &Grammar) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(row) = self.actions.get(state) {
            for (terminal, cell) in row.iter().enumerate() {
                if cell.candidates.is_empty() {
                    continue;
                }
                let name = if terminal >= self.terminal_count {
                    "$".to_string()
                } else {
                    grammar.terminal_name(terminal).to_string()
                };
                let resolved = cell
                    .resolved
                    .map(|a| a.render(grammar))
                    .unwrap_or_else(|| "error".to_string());
                let candidates = cell
                    .candidates
                    .iter()
                    .map(|a| a.render(grammar))
                    .collect::<Vec<_>>()
                    .join(" / ");
                out.push(format!("{name}: {resolved}  [{candidates}]"));
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
struct CanonicalState {
    items: Vec<Lr1Item>,
    kernel: Vec<Lr1Item>,
    transitions: Vec<(Symbol, usize)>,
}

#[derive(Default)]
struct MergedBuilder {
    items: BTreeSet<Lr1Item>,
    kernel: BTreeSet<Lr1Item>,
    transitions: BTreeMap<Symbol, usize>,
}

fn closure(
    grammar: &Grammar,
    kernel: &[Lr1Item],
    analysis: &GrammarAnalysis,
    limits: &TableLimits,
) -> Result<Vec<Lr1Item>, TableError> {
    let mut set: BTreeSet<Lr1Item> = kernel.iter().copied().collect();
    let mut queue: VecDeque<Lr1Item> = kernel.iter().copied().collect();
    while let Some(item) = queue.pop_front() {
        let len = production_len(grammar, item.production);
        if item.dot >= len {
            continue;
        }
        let Some(Symbol::Nonterminal(nt)) = production_symbol(grammar, item.production, item.dot)
        else {
            continue;
        };
        let aug = item.production == augmented_production(grammar);
        let lookaheads = if aug {
            let mut set = BTreeSet::new();
            set.insert(item.lookahead);
            set
        } else {
            let rhs = &grammar.productions[item.production].rhs;
            analysis.first_of_tail(rhs, item.dot + 1, item.lookahead)
        };
        for &pid in grammar.productions_for(nt) {
            for &lookahead in &lookaheads {
                let next = Lr1Item::new(pid, 0, lookahead);
                if set.insert(next) {
                    queue.push_back(next);
                    if set.len() > limits.max_items_per_state {
                        return Err(TableError::TooManyItems {
                            state: 0,
                            limit: limits.max_items_per_state,
                        });
                    }
                }
            }
        }
    }
    Ok(set.into_iter().collect())
}

fn successors(grammar: &Grammar, items: &[Lr1Item]) -> BTreeMap<Symbol, Vec<Lr1Item>> {
    let mut out: BTreeMap<Symbol, Vec<Lr1Item>> = BTreeMap::new();
    for &item in items {
        if let Some(sym) = production_symbol(grammar, item.production, item.dot) {
            out.entry(sym)
                .or_default()
                .push(Lr1Item::new(item.production, item.dot + 1, item.lookahead));
        }
    }
    out
}

fn build_canonical(
    grammar: &Grammar,
    analysis: &GrammarAnalysis,
    limits: &TableLimits,
) -> Result<Vec<CanonicalState>, TableError> {
    let eof = analysis.eof;
    let aug = augmented_production(grammar);
    let start_kernel = vec![Lr1Item::new(aug, 0, eof)];
    let start_items = closure(grammar, &start_kernel, analysis, limits)?;
    let mut states = vec![CanonicalState {
        items: start_items.clone(),
        kernel: start_kernel,
        transitions: Vec::new(),
    }];
    let mut index: HashMap<Vec<Lr1Item>, usize> = HashMap::new();
    index.insert(start_items, 0);
    let mut cursor = 0usize;
    while cursor < states.len() {
        let items = states[cursor].items.clone();
        let mut transitions = Vec::new();
        let mut next_states = Vec::new();
        for (symbol, kernel) in successors(grammar, &items) {
            let closed = closure(grammar, &kernel, analysis, limits)?;
            let target = if let Some(&existing) = index.get(&closed) {
                existing
            } else {
                if states.len() + next_states.len() >= limits.max_canonical_states {
                    return Err(TableError::TooManyStates {
                        limit: limits.max_canonical_states,
                    });
                }
                let id = states.len() + next_states.len();
                index.insert(closed.clone(), id);
                next_states.push(CanonicalState {
                    items: closed,
                    kernel,
                    transitions: Vec::new(),
                });
                id
            };
            transitions.push((symbol, target));
        }
        states[cursor].transitions = transitions;
        states.extend(next_states);
        cursor += 1;
    }
    Ok(states)
}

fn merge_canonical(
    grammar: &Grammar,
    canonical: &[CanonicalState],
) -> Result<Vec<LalrState>, TableError> {
    let mut core_index: HashMap<Vec<(usize, usize)>, usize> = HashMap::new();
    let mut builders: Vec<MergedBuilder> = Vec::new();
    let mut mapping = Vec::with_capacity(canonical.len());
    for state in canonical {
        let mut core: Vec<(usize, usize)> = state
            .kernel
            .iter()
            .map(|item| (item.production, item.dot))
            .collect();
        core.sort_unstable();
        core.dedup();
        let id = if let Some(&existing) = core_index.get(&core) {
            existing
        } else {
            let id = builders.len();
            core_index.insert(core, id);
            builders.push(MergedBuilder::default());
            id
        };
        mapping.push(id);
        builders[id].items.extend(state.items.iter().copied());
        builders[id].kernel.extend(state.kernel.iter().copied());
    }
    for (canonical_id, state) in canonical.iter().enumerate() {
        let merged_id = mapping[canonical_id];
        for (symbol, target) in &state.transitions {
            let target = mapping.get(*target).copied().ok_or_else(|| {
                TableError::Internal(format!(
                    "transition target {target} missing while merging"
                ))
            })?;
            match builders[merged_id].transitions.get(symbol) {
                Some(existing) if *existing != target => {
                    return Err(TableError::Internal(format!(
                        "LALR merge disagreed on {} target ({} vs {})",
                        symbol_name(grammar, *symbol),
                        existing,
                        target
                    )));
                }
                Some(_) => {}
                None => {
                    builders[merged_id].transitions.insert(*symbol, target);
                }
            }
        }
    }
    Ok(builders
        .into_iter()
        .enumerate()
        .map(|(id, b)| LalrState {
            id,
            items: b.items.into_iter().collect(),
            kernel: b.kernel.into_iter().collect(),
            transitions: b.transitions.into_iter().collect(),
        })
        .collect())
}

fn symbol_name(grammar: &Grammar, symbol: Symbol) -> String {
    match symbol {
        Symbol::Terminal(t) => grammar.terminal_name(t).to_string(),
        Symbol::Nonterminal(n) => grammar.nonterminal_name(n).to_string(),
    }
}

fn precedence_choice(
    grammar: &Grammar,
    terminal: usize,
    production: usize,
) -> (Option<Action>, Resolution, String) {
    let terminal_prec = grammar.terminals.get(terminal).and_then(|t| t.precedence);
    let production_prec = grammar
        .production(production)
        .and_then(|p| p.precedence);
    match (terminal_prec, production_prec) {
        (Some(tp), Some(pp)) => {
            if tp.level > pp.level {
                (
                    Some(Action::Shift(usize::MAX)),
                    Resolution::PrecedenceShift,
                    format!(
                        "terminal precedence {} beats production precedence {}",
                        tp.level, pp.level
                    ),
                )
            } else if tp.level < pp.level {
                (
                    Some(Action::Reduce(production)),
                    Resolution::PrecedenceReduce,
                    format!(
                        "production precedence {} beats terminal precedence {}",
                        pp.level, tp.level
                    ),
                )
            } else {
                match tp.assoc {
                    Assoc::Left => (
                        Some(Action::Reduce(production)),
                        Resolution::PrecedenceReduce,
                        format!("equal precedence {} with left associativity reduces", tp.level),
                    ),
                    Assoc::Right => (
                        Some(Action::Shift(usize::MAX)),
                        Resolution::PrecedenceShift,
                        format!("equal precedence {} with right associativity shifts", tp.level),
                    ),
                    Assoc::NonAssoc => (
                        None,
                        Resolution::NonAssoc,
                        format!(
                            "equal precedence {} is non-associative, so this cell is an error",
                            tp.level
                        ),
                    ),
                }
            }
        }
        (None, _) => (
            None,
            Resolution::Unresolved,
            "terminal has no precedence level".to_string(),
        ),
        (_, None) => (
            None,
            Resolution::Unresolved,
            "production has no precedence level".to_string(),
        ),
    }
}

fn resolve_cell(
    grammar: &Grammar,
    state: usize,
    terminal: usize,
    candidates: Vec<Action>,
    conflicts: &mut Vec<Conflict>,
) -> Cell {
    let mut cell = Cell {
        candidates,
        resolved: None,
        conflict: None,
    };
    if cell.candidates.is_empty() {
        return cell;
    }
    if cell.candidates.len() == 1 {
        cell.resolved = Some(cell.candidates[0]);
        return cell;
    }
    let shifts: Vec<usize> = cell
        .candidates
        .iter()
        .filter_map(|a| match a {
            Action::Shift(s) => Some(*s),
            _ => None,
        })
        .collect();
    let reduces: Vec<usize> = cell
        .candidates
        .iter()
        .filter_map(|a| match a {
            Action::Reduce(p) => Some(*p),
            _ => None,
        })
        .collect();
    let accepts = cell
        .candidates
        .iter()
        .any(|a| matches!(a, Action::Accept));

    let (kind, resolved, resolution, explanation) = if accepts {
        (
            ConflictKind::Accept,
            None,
            Resolution::Unresolved,
            "accept cannot share a cell with another action".to_string(),
        )
    } else if shifts.len() == 1 && reduces.len() == 1 {
        let (choice, resolution, note) = precedence_choice(grammar, terminal, reduces[0]);
        let resolved = choice.map(|a| match a {
            Action::Shift(_) => Action::Shift(shifts[0]),
            other => other,
        });
        (
            ConflictKind::ShiftReduce,
            resolved,
            resolution,
            note,
        )
    } else if shifts.is_empty() && !reduces.is_empty() {
        (
            ConflictKind::ReduceReduce,
            None,
            Resolution::Unresolved,
            "two or more productions reduce on the same lookahead".to_string(),
        )
    } else if shifts.len() == 1 && reduces.len() > 1 {
        // A shift wins only if terminal precedence beats every competing
        // reduction. Otherwise the cell remains unresolved.
        let mut all_shift = true;
        let mut notes = Vec::new();
        for production in &reduces {
            let (choice, resolution, note) = precedence_choice(grammar, terminal, *production);
            notes.push(note);
            if !matches!(
                (choice, resolution),
                (Some(Action::Shift(_)), Resolution::PrecedenceShift)
            ) {
                all_shift = false;
            }
        }
        if all_shift {
            (
                ConflictKind::Mixed,
                Some(Action::Shift(shifts[0])),
                Resolution::PrecedenceShift,
                format!("shift beats all reductions: {}", notes.join("; ")),
            )
        } else {
            (
                ConflictKind::Mixed,
                None,
                Resolution::Unresolved,
                format!(
                    "shift competes with {} reductions and precedence does not settle all: {}",
                    reduces.len(),
                    notes.join("; ")
                ),
            )
        }
    } else {
        (
            ConflictKind::Mixed,
            None,
            Resolution::Unresolved,
            "multiple shift targets or an unexpected action combination".to_string(),
        )
    };

    let conflict = Conflict {
        state,
        terminal,
        kind,
        actions: cell.candidates.clone(),
        resolved,
        resolution,
        explanation,
    };
    cell.resolved = resolved;
    let index = conflicts.len();
    cell.conflict = Some(index);
    conflicts.push(conflict);
    cell
}

/// Builds a complete LALR(1) table.
pub fn build(grammar: &Grammar, limits: TableLimits) -> Result<LalrTable, TableError> {
    let analysis = GrammarAnalysis::analyze(grammar);
    let eof = analysis.eof;
    let canonical = build_canonical(grammar, &analysis, &limits)?;
    let merged = merge_canonical(grammar, &canonical)?;
    let cells = merged
        .len()
        .saturating_mul(eof.saturating_add(1));
    if cells > limits.max_cells {
        return Err(TableError::TooManyCells {
            states: merged.len(),
            terminals: eof + 1,
            limit: limits.max_cells,
        });
    }
    let aug = augmented_production(grammar);
    let mut candidate_sets: Vec<Vec<BTreeSet<Action>>> = (0..merged.len())
        .map(|_| vec![BTreeSet::new(); eof + 1])
        .collect();
    let mut gotos: Vec<Vec<Option<usize>>> =
        (0..merged.len()).map(|_| vec![None; grammar.nonterminals.len()]).collect();
    for state in &merged {
        for (symbol, target) in &state.transitions {
            match symbol {
                Symbol::Terminal(t) => {
                    if let Some(row) = candidate_sets.get_mut(state.id) {
                        if let Some(set) = row.get_mut(*t) {
                            set.insert(Action::Shift(*target));
                        }
                    }
                }
                Symbol::Nonterminal(nt) => {
                    if let Some(row) = gotos.get_mut(state.id) {
                        if let Some(slot) = row.get_mut(*nt) {
                            *slot = Some(*target);
                        }
                    }
                }
            }
        }
        for item in &state.items {
            let len = production_len(grammar, item.production);
            if item.dot != len {
                continue;
            }
            if item.production == aug {
                if let Some(row) = candidate_sets.get_mut(state.id) {
                    if let Some(set) = row.get_mut(item.lookahead) {
                        set.insert(Action::Accept);
                    }
                }
            } else if let Some(row) = candidate_sets.get_mut(state.id) {
                if let Some(set) = row.get_mut(item.lookahead) {
                    set.insert(Action::Reduce(item.production));
                }
            }
        }
    }

    let mut conflicts = Vec::new();
    let mut actions: Vec<Vec<Cell>> = Vec::with_capacity(merged.len());
    for (state_id, row) in candidate_sets.into_iter().enumerate() {
        let mut cells_row = Vec::with_capacity(row.len());
        for (terminal, candidates) in row.into_iter().enumerate() {
            let candidates: Vec<Action> = candidates.into_iter().collect();
            cells_row.push(resolve_cell(
                grammar,
                state_id,
                terminal,
                candidates,
                &mut conflicts,
            ));
        }
        actions.push(cells_row);
    }

    let items = merged.iter().map(|s| s.items.len()).sum();
    let transitions = merged.iter().map(|s| s.transitions.len()).sum();
    let unresolved_conflicts = conflicts.iter().filter(|c| c.is_unresolved()).count();
    let stats = TableStats {
        canonical_states: canonical.len(),
        states: merged.len(),
        items,
        transitions,
        cells,
        conflicts: conflicts.len(),
        unresolved_conflicts,
    };
    Ok(LalrTable {
        states: merged,
        actions,
        gotos,
        conflicts,
        stats,
        augmented_production: aug,
        terminal_count: grammar.terminals.len(),
        nonterminal_count: grammar.nonterminals.len(),
        production_count: grammar.productions.len(),
        start_nonterminal: grammar.start,
    })
}

/// Builds a table with default limits.
pub fn build_default(grammar: &Grammar) -> Result<LalrTable, TableError> {
    build(grammar, TableLimits::default())
}

/// Renders a production's LR(0) text for callers that only have an id.
pub fn production_text(grammar: &Grammar, production: usize) -> String {
    let _ = production_lhs(grammar, production);
    match grammar.production(production) {
        Some(p) => p.display(grammar),
        None => "S' -> S".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(src: &str) -> (Grammar, LalrTable) {
        let g = Grammar::parse(src).unwrap_or_else(|d| panic!("{d:#?}"));
        let t = build_default(&g).unwrap_or_else(|e| panic!("{e}"));
        (g, t)
    }

    const AMBIGUOUS: &str = r#"
        %token N /[0-9]+/
        %token PLUS "+"
        %token STAR "*"
        %ignore WS / +/
        e : e PLUS e | e STAR e | N ;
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

    #[test]
    fn builds_clean_table_for_layered_grammar() {
        let (g, t) = table(UNAMBIGUOUS);
        assert!(t.is_clean(), "{:?}", t.conflicts);
        assert!(t.states.len() > 5);
        assert_eq!(t.conflicts.len(), 0);
        assert_eq!(t.stats.cells, t.actions.len() * (g.terminals.len() + 1));
        assert!(t.matches_grammar(&g));
    }

    #[test]
    fn ambiguous_expression_has_shift_reduce_conflicts() {
        let (_, t) = table(AMBIGUOUS);
        assert!(!t.is_clean());
        assert!(t
            .conflicts
            .iter()
            .any(|c| c.kind == ConflictKind::ShiftReduce && c.is_unresolved()));
        assert!(t.unresolved_count() > 0);
    }

    #[test]
    fn precedence_resolves_shift_reduce_conflicts() {
        let (g, t) = table(PRECEDENCE);
        assert!(t.is_clean(), "{:?}", t.conflicts);
        assert!(!t.conflicts.is_empty());
        assert!(t
            .conflicts
            .iter()
            .all(|c| c.resolution != Resolution::Unresolved));
        // The cell on PLUS after e PLUS e must reduce by the PLUS production.
        let plus = g.terminal_by_literal("+").unwrap();
        let star = g.terminal_by_literal("*").unwrap();
        let mut found_shift = false;
        let mut found_reduce = false;
        for state in 0..t.state_count() {
            if let Some(c) = t.conflict(state, plus) {
                if c.resolution == Resolution::PrecedenceReduce {
                    found_reduce = true;
                }
            }
            if let Some(c) = t.conflict(state, star) {
                if c.resolution == Resolution::PrecedenceShift {
                    found_shift = true;
                }
            }
        }
        assert!(found_reduce, "expected a reduce on PLUS: {:?}", t.conflicts);
        assert!(found_shift, "expected a shift on STAR: {:?}", t.conflicts);
    }

    #[test]
    fn dangling_else_reports_conflict() {
        let (g, t) = table(
            r#"
            %token IF "if"
            %token THEN "then"
            %token ELSE "else"
            %token OTHER "other"
            %ignore WS / +/
            stmt : IF expr THEN stmt | IF expr THEN stmt ELSE stmt | OTHER ;
            expr : OTHER ;
            "#,
        );
        assert!(!t.is_clean());
        let else_term = g.terminal_by_literal("else").unwrap();
        assert!(t
            .conflicts
            .iter()
            .any(|c| c.terminal == else_term && c.kind == ConflictKind::ShiftReduce));
    }

    #[test]
    fn lalr_not_slr_grammar_is_clean() {
        // This grammar is LALR(1) but not SLR(1). Canonical LR(1) merging must
        // not invent a reduce/reduce conflict here.
        let (g, t) = table(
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
        assert!(t.is_clean(), "conflicts: {:?}", t.conflicts);
        assert!(t.conflicts.is_empty());
        assert!(t.matches_grammar(&g));
    }

    #[test]
    fn reduce_reduce_conflict_is_unresolved() {
        let (_, t) = table(
            r#"
            %token X "x"
            s : a | b ;
            a : X ;
            b : X ;
            "#,
        );
        assert!(t
            .conflicts
            .iter()
            .any(|c| c.kind == ConflictKind::ReduceReduce && c.is_unresolved()));
    }

    #[test]
    fn table_build_is_deterministic() {
        let (_, a) = table(AMBIGUOUS);
        let (_, b) = table(AMBIGUOUS);
        assert_eq!(a.states, b.states);
        assert_eq!(a.actions, b.actions);
        assert_eq!(a.conflicts, b.conflicts);
        assert_eq!(a.stats, b.stats);
        assert_eq!(a.item_strings(0, &Grammar::parse(AMBIGUOUS).unwrap()), b.item_strings(0, &Grammar::parse(AMBIGUOUS).unwrap()));
    }

    #[test]
    fn limits_produce_errors() {
        let g = Grammar::parse(AMBIGUOUS).unwrap();
        let err = build(
            &g,
            TableLimits {
                max_canonical_states: 1,
                max_items_per_state: 1000,
                max_cells: 1000,
            },
        )
        .unwrap_err();
        assert!(matches!(err, TableError::TooManyStates { .. }));

        let err = build(
            &g,
            TableLimits {
                max_canonical_states: 1000,
                max_items_per_state: 1,
                max_cells: 1000,
            },
        )
        .unwrap_err();
        assert!(matches!(err, TableError::TooManyItems { .. }));

        let err = build(
            &g,
            TableLimits {
                max_canonical_states: 1000,
                max_items_per_state: 1000,
                max_cells: 1,
            },
        )
        .unwrap_err();
        assert!(matches!(err, TableError::TooManyCells { .. }));
    }

    #[test]
    fn item_and_action_views_are_populated() {
        let (g, t) = table(UNAMBIGUOUS);
        assert!(!t.item_strings(0, &g).is_empty());
        assert!(!t.states[0].kernel_strings(&g).is_empty());
        assert!(!t.states[0].transition_strings(&g).is_empty());
        assert!(!t.action_summary(0, &g).is_empty());
        assert!(t.states[0].goto(Symbol::Terminal(0)).is_some());
        assert_eq!(t.action(999, 0), None);
        assert_eq!(t.cell(999, 0), None);
        assert!(t.candidates(999, 0).is_empty());
        assert!(t.unresolved_conflicts().count() == t.unresolved_count());
        assert!(t.eof() == g.terminals.len());
    }
}

//! LALR actions, conflicts and their human-readable explanations.

use braid_grammar::Grammar;
use std::fmt;

/// One parser action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    Accept,
    Reduce(usize),
    Shift(usize),
}

impl Action {
    pub fn kind_str(self) -> &'static str {
        match self {
            Action::Accept => "accept",
            Action::Reduce(_) => "reduce",
            Action::Shift(_) => "shift",
        }
    }

    pub fn target(self) -> Option<usize> {
        match self {
            Action::Shift(state) => Some(state),
            _ => None,
        }
    }

    pub fn production(self) -> Option<usize> {
        match self {
            Action::Reduce(production) => Some(production),
            _ => None,
        }
    }

    pub fn render(self, grammar: &Grammar) -> String {
        match self {
            Action::Accept => "accept".to_string(),
            Action::Shift(state) => format!("shift state {state}"),
            Action::Reduce(production) => format!(
                "reduce {}",
                grammar
                    .production(production)
                    .map(|p| p.display(grammar))
                    .unwrap_or_else(|| format!("p{production}"))
            ),
        }
    }
}

/// What sort of conflict a cell contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    ShiftReduce,
    ReduceReduce,
    Mixed,
    Accept,
}

impl ConflictKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ConflictKind::ShiftReduce => "shift/reduce",
            ConflictKind::ReduceReduce => "reduce/reduce",
            ConflictKind::Mixed => "mixed",
            ConflictKind::Accept => "accept",
        }
    }
}

/// How a conflict was treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// A single action remains.
    Unique,
    /// Precedence selected the shift.
    PrecedenceShift,
    /// Precedence selected a reduce.
    PrecedenceReduce,
    /// Equal non-associative precedence makes the cell an error.
    NonAssoc,
    /// No rule selects a winner; the parser refuses the cell.
    Unresolved,
}

impl Resolution {
    pub const fn as_str(self) -> &'static str {
        match self {
            Resolution::Unique => "unique",
            Resolution::PrecedenceShift => "precedence selected shift",
            Resolution::PrecedenceReduce => "precedence selected reduce",
            Resolution::NonAssoc => "non-associativity made this an error",
            Resolution::Unresolved => "unresolved",
        }
    }

    pub fn is_resolved(self) -> bool {
        matches!(
            self,
            Resolution::Unique | Resolution::PrecedenceShift | Resolution::PrecedenceReduce
        )
    }
}

/// A reported conflict. Resolved precedence conflicts are kept deliberately:
/// the developer should see that the grammar needed precedence rather than
/// believing the conflict vanished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub state: usize,
    pub terminal: usize,
    pub kind: ConflictKind,
    pub actions: Vec<Action>,
    pub resolved: Option<Action>,
    pub resolution: Resolution,
    pub explanation: String,
}

impl Conflict {
    pub fn is_unresolved(&self) -> bool {
        !self.resolution.is_resolved()
    }

    pub fn term_name(&self, grammar: &Grammar) -> String {
        if self.terminal >= grammar.terminals.len() {
            "$".to_string()
        } else {
            grammar.terminal_name(self.terminal).to_string()
        }
    }

    pub fn summary(&self, grammar: &Grammar) -> String {
        let actions = self
            .actions
            .iter()
            .map(|a| a.render(grammar))
            .collect::<Vec<_>>()
            .join(" / ");
        let resolution = match self.resolved {
            Some(action) => action.render(grammar),
            None => self.resolution.as_str().to_string(),
        };
        format!(
            "state {} on {}: {} conflict [{}]; {}",
            self.state,
            self.term_name(grammar),
            self.kind.as_str(),
            actions,
            resolution
        )
    }
}

impl fmt::Display for ConflictKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grammar() -> Grammar {
        Grammar::parse("%token A \"a\"\ns : A ;").unwrap()
    }

    #[test]
    fn actions_render_and_compare() {
        let g = grammar();
        assert_eq!(Action::Accept.render(&g), "accept");
        assert_eq!(Action::Shift(3).render(&g), "shift state 3");
        assert!(Action::Reduce(0).render(&g).contains("reduce s -> A"));
        assert_eq!(Action::Shift(2).target(), Some(2));
        assert_eq!(Action::Reduce(0).production(), Some(0));
        assert_eq!(Action::Accept.kind_str(), "accept");
    }

    #[test]
    fn conflict_summary_mentions_resolution() {
        let g = grammar();
        let c = Conflict {
            state: 1,
            terminal: 0,
            kind: ConflictKind::ShiftReduce,
            actions: vec![Action::Shift(2), Action::Reduce(0)],
            resolved: Some(Action::Shift(2)),
            resolution: Resolution::PrecedenceShift,
            explanation: "precedence".into(),
        };
        assert!(!c.is_unresolved());
        let text = c.summary(&g);
        assert!(text.contains("shift/reduce"));
        assert!(text.contains("shift state 2"));
        assert!(text.contains("A"));
        assert_eq!(c.term_name(&g), "A");
        let eof = Conflict { terminal: 99, ..c };
        assert_eq!(eof.term_name(&g), "$");
    }

    #[test]
    fn unresolved_is_not_resolved() {
        assert!(!Resolution::Unresolved.is_resolved());
        assert!(!Resolution::NonAssoc.is_resolved());
        assert!(Resolution::PrecedenceReduce.is_resolved());
        assert_eq!(ConflictKind::Mixed.to_string(), "mixed");
    }
}

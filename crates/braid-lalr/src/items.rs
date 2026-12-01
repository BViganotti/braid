//! LR item types and augmented-production helpers.

use braid_grammar::{Grammar, Symbol};
use std::fmt;

/// An LR(0) item: a production and a dot position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Item {
    pub production: usize,
    pub dot: usize,
}

/// An LR(1) item: an LR(0) item plus a lookahead terminal or EOF marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Lr1Item {
    pub production: usize,
    pub dot: usize,
    pub lookahead: usize,
}

impl Lr1Item {
    pub fn new(production: usize, dot: usize, lookahead: usize) -> Self {
        Self {
            production,
            dot,
            lookahead,
        }
    }

    pub fn core(self) -> Item {
        Item {
            production: self.production,
            dot: self.dot,
        }
    }
}

/// The augmented production id is one past the grammar's productions.
pub fn augmented_production(grammar: &Grammar) -> usize {
    grammar.productions.len()
}

/// Length of a production's right-hand side; the augmented production has one.
pub fn production_len(grammar: &Grammar, production: usize) -> usize {
    if production == augmented_production(grammar) {
        1
    } else {
        grammar
            .production(production)
            .map(|p| p.rhs.len())
            .unwrap_or(0)
    }
}

/// The left-hand side of a production. Returns `None` for the augmented rule.
pub fn production_lhs(grammar: &Grammar, production: usize) -> Option<usize> {
    if production == augmented_production(grammar) {
        None
    } else {
        grammar.production(production).map(|p| p.lhs)
    }
}

/// The symbol at `dot`, if any.
pub fn production_symbol(grammar: &Grammar, production: usize, dot: usize) -> Option<Symbol> {
    if production == augmented_production(grammar) {
        if dot == 0 {
            Some(Symbol::Nonterminal(grammar.start))
        } else {
            None
        }
    } else {
        grammar
            .production(production)
            .and_then(|p| p.rhs.get(dot).copied())
    }
}

/// Renders an item as `lhs -> alpha . beta , lookahead`.
pub fn display_item(grammar: &Grammar, item: Lr1Item) -> String {
    let aug = item.production == augmented_production(grammar);
    let lookahead = if item.lookahead >= grammar.terminals.len() {
        "$".to_string()
    } else {
        grammar.terminal_name(item.lookahead).to_string()
    };
    if aug {
        let dot = if item.dot == 0 { ". S" } else { "S ." };
        return format!("S' -> {dot} , {lookahead}");
    }
    let lhs = production_lhs(grammar, item.production)
        .map(|n| grammar.nonterminal_name(n))
        .unwrap_or("?");
    let rhs = &grammar.productions[item.production].rhs;
    let mut text = String::new();
    for (index, sym) in rhs.iter().enumerate() {
        if index == item.dot {
            text.push_str(". ");
        }
        match sym {
            Symbol::Terminal(t) => text.push_str(grammar.terminal_name(*t)),
            Symbol::Nonterminal(n) => text.push_str(grammar.nonterminal_name(*n)),
        }
        text.push(' ');
    }
    if item.dot >= rhs.len() {
        text.push_str(". ");
    }
    format!("{lhs} -> {} , {lookahead}", text.trim_end())
}

/// Renders an LR(0) core item for the kernel view.
pub fn display_core(grammar: &Grammar, item: Item) -> String {
    display_item(
        grammar,
        Lr1Item::new(item.production, item.dot, grammar.terminals.len()),
    )
    .trim_end_matches(" , $")
    .to_string()
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "p{}@{}", self.production, self.dot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn augmented_helpers() {
        let g = Grammar::parse("s : \"a\" ;").unwrap();
        let aug = augmented_production(&g);
        assert_eq!(aug, 1);
        assert_eq!(production_len(&g, aug), 1);
        assert_eq!(production_len(&g, 0), 1);
        assert_eq!(production_lhs(&g, aug), None);
        assert_eq!(production_lhs(&g, 0), Some(0));
        assert_eq!(
            production_symbol(&g, aug, 0),
            Some(Symbol::Nonterminal(0))
        );
        assert_eq!(production_symbol(&g, aug, 1), None);
    }

    #[test]
    fn item_display_places_dot() {
        let g = Grammar::parse("%token A \"a\"\ns : A A ;").unwrap();
        let text = display_item(&g, Lr1Item::new(0, 1, 0));
        assert!(text.contains("s -> A . A"));
        assert!(text.contains(", A"));
        let text = display_item(&g, Lr1Item::new(0, 0, g.terminals.len()));
        assert!(text.contains(". A A"));
        assert!(text.contains("$"));
        assert!(display_core(&g, Item { production: 0, dot: 0 }).contains("s -> . A A"));
    }

    #[test]
    fn core_roundtrip() {
        let item = Lr1Item::new(3, 2, 7);
        assert_eq!(item.core(), Item { production: 3, dot: 2 });
        assert_eq!(Item { production: 1, dot: 0 }.to_string(), "p1@0");
    }
}

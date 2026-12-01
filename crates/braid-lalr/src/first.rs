//! FIRST/FOLLOW and nullability analysis.

use braid_grammar::{Grammar, Symbol};
use std::collections::BTreeSet;

/// Nullable, FIRST and FOLLOW sets for one grammar.
///
/// The end-of-input marker is `grammar.terminals.len()`. It is not a real
/// terminal and cannot be scanned.
#[derive(Clone, Debug)]
pub struct GrammarAnalysis {
    pub nullable: Vec<bool>,
    pub first: Vec<BTreeSet<usize>>,
    pub follow: Vec<BTreeSet<usize>>,
    pub eof: usize,
}

impl GrammarAnalysis {
    pub fn analyze(grammar: &Grammar) -> Self {
        let nullable = grammar.nullable_nonterminals();
        let first = grammar.first_sets(&nullable);
        let eof = grammar.terminals.len();
        let mut follow = vec![BTreeSet::new(); grammar.nonterminals.len()];
        if grammar.start < follow.len() {
            follow[grammar.start].insert(eof);
        }
        loop {
            let mut changed = false;
            for p in &grammar.productions {
                for (index, sym) in p.rhs.iter().enumerate() {
                    let Symbol::Nonterminal(b) = sym else {
                        continue;
                    };
                    if *b >= follow.len() {
                        continue;
                    }
                    let tail = &p.rhs[index + 1..];
                    let tail_first = first_of_symbols(tail, &nullable, &first);
                    for t in tail_first {
                        if follow[*b].insert(t) {
                            changed = true;
                        }
                    }
                    if tail.iter().all(|s| match s {
                        Symbol::Terminal(_) => false,
                        Symbol::Nonterminal(n) => nullable.get(*n).copied().unwrap_or(false),
                    }) {
                        let lhs_follow = follow.get(p.lhs).cloned().unwrap_or_default();
                        for t in lhs_follow {
                            if follow[*b].insert(t) {
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Self {
            nullable,
            first,
            follow,
            eof,
        }
    }

    pub fn first_of_tail(
        &self,
        symbols: &[Symbol],
        from: usize,
        lookahead: usize,
    ) -> BTreeSet<usize> {
        let tail = symbols.get(from..).unwrap_or(&[]);
        let mut out = first_of_symbols(tail, &self.nullable, &self.first);
        if symbols_nullable(tail, &self.nullable) {
            out.insert(lookahead);
        }
        out
    }

    pub fn is_nullable(&self, nt: usize) -> bool {
        self.nullable.get(nt).copied().unwrap_or(false)
    }

    pub fn follow_of(&self, nt: usize) -> &BTreeSet<usize> {
        static EMPTY: BTreeSet<usize> = BTreeSet::new();
        self.follow.get(nt).unwrap_or(&EMPTY)
    }

    pub fn first_of(&self, nt: usize) -> &BTreeSet<usize> {
        static EMPTY: BTreeSet<usize> = BTreeSet::new();
        self.first.get(nt).unwrap_or(&EMPTY)
    }
}

/// Whether an entire symbol string can derive ε.
pub fn symbols_nullable(symbols: &[Symbol], nullable: &[bool]) -> bool {
    symbols.iter().all(|sym| match sym {
        Symbol::Terminal(_) => false,
        Symbol::Nonterminal(n) => nullable.get(*n).copied().unwrap_or(false),
    })
}

/// FIRST of a symbol string. Does not add a lookahead.
pub fn first_of_symbols(
    symbols: &[Symbol],
    nullable: &[bool],
    first: &[BTreeSet<usize>],
) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for sym in symbols {
        match sym {
            Symbol::Terminal(t) => {
                out.insert(*t);
                break;
            }
            Symbol::Nonterminal(n) => {
                if let Some(set) = first.get(*n) {
                    out.extend(set.iter().copied());
                }
                if !nullable.get(*n).copied().unwrap_or(false) {
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis(src: &str) -> (Grammar, GrammarAnalysis) {
        let g = Grammar::parse(src).unwrap();
        let a = GrammarAnalysis::analyze(&g);
        (g, a)
    }

    #[test]
    fn nullable_and_first() {
        let (g, a) = analysis(
            "%token A \"a\"\n%token B \"b\"\ns : x A ;\nx : y B | ;\ny : A ;",
        );
        let x = g.nonterminal_index("x").unwrap();
        assert!(a.is_nullable(x));
        let s = g.start;
        assert!(!a.is_nullable(s));
        let first_s: Vec<usize> = a.first_of(s).iter().copied().collect();
        assert!(first_s.contains(&g.terminal_by_literal("a").unwrap()));
        assert!(!first_s.contains(&g.terminal_by_literal("b").unwrap()));
    }

    #[test]
    fn follow_uses_tail_and_nullable_propagation() {
        let (g, a) = analysis(
            "%token A \"a\"\n%token B \"b\"\n%token C \"c\"\ns : x B ;\nx : A | ;\ny : x C ;",
        );
        let x = g.nonterminal_index("x").unwrap();
        let b = g.terminal_by_literal("b").unwrap();
        let c = g.terminal_by_literal("c").unwrap();
        assert!(a.follow_of(x).contains(&b));
        assert!(a.follow_of(x).contains(&c));
    }

    #[test]
    fn follow_contains_eof_for_start() {
        let (_, a) = analysis("s : \"a\" ;");
        assert!(a.follow_of(0).contains(&a.eof));
    }

    #[test]
    fn cyclic_nullable_sets_terminate() {
        let (g, a) = analysis("s : a ;\na : a | ;\n");
        let s = g.start;
        assert!(a.is_nullable(s));
        assert!(a.follow_of(s).contains(&a.eof));
        let _ = a.first_of_tail(&[Symbol::Nonterminal(s)], 0, a.eof);
    }

    #[test]
    fn first_of_tail_adds_lookahead_when_nullable() {
        let (g, a) = analysis("s : x ;\nx : | \"x\" ;");
        let x = g.nonterminal_index("x").unwrap();
        let set = a.first_of_tail(&[Symbol::Nonterminal(x)], 0, a.eof);
        assert!(set.contains(&a.eof));
        assert!(set.contains(&g.terminal_by_literal("x").unwrap()));
    }
}

//! Independent bounded derivation enumerator used as a parser oracle.
//!
//! For small non-left-recursive grammars, the reference enumerates every
//! terminal sequence derivable up to a token bound, then compares this finite
//! language with Earley acceptance over all terminal sequences. The product
//! never uses this code.

use braid_earley::{EarleyLimits, accepts};
use braid_grammar::{Grammar, Symbol, TerminalPattern, Token};
use std::collections::BTreeSet;

fn combine(
    left: BTreeSet<Vec<usize>>,
    right: BTreeSet<Vec<usize>>,
    max_len: usize,
) -> BTreeSet<Vec<usize>> {
    let mut out = BTreeSet::new();
    for a in &left {
        for b in &right {
            if a.len() + b.len() > max_len {
                continue;
            }
            let mut merged = a.clone();
            merged.extend_from_slice(b);
            out.insert(merged);
            if out.len() > 20_000 {
                return out;
            }
        }
    }
    out
}

fn rhs_sequences(
    grammar: &Grammar,
    rhs: &[Symbol],
    max_len: usize,
    depth: usize,
) -> BTreeSet<Vec<usize>> {
    let mut current: BTreeSet<Vec<usize>> = [Vec::new()].into_iter().collect();
    for sym in rhs {
        let item = match sym {
            Symbol::Terminal(t) => {
                let mut set = BTreeSet::new();
                if max_len >= 1 {
                    set.insert(vec![*t]);
                }
                set
            }
            Symbol::Nonterminal(n) => derive(grammar, *n, max_len, depth.saturating_sub(1)),
        };
        current = combine(current, item, max_len);
        if current.is_empty() {
            break;
        }
    }
    current
}

fn derive(
    grammar: &Grammar,
    nonterminal: usize,
    max_len: usize,
    depth: usize,
) -> BTreeSet<Vec<usize>> {
    let mut out = BTreeSet::new();
    if depth == 0 {
        return out;
    }
    for &production in grammar.productions_for(nonterminal) {
        let Some(p) = grammar.production(production) else {
            continue;
        };
        for sequence in rhs_sequences(grammar, &p.rhs, max_len, depth) {
            out.insert(sequence);
            if out.len() > 20_000 {
                return out;
            }
        }
    }
    out
}

fn reference_language(grammar: &Grammar, max_len: usize) -> BTreeSet<Vec<usize>> {
    derive(grammar, grammar.start, max_len, max_len + 3)
}

fn all_terminal_sequences(terminals: usize, max_len: usize) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new()];
    let mut frontier = vec![Vec::new()];
    for _ in 0..max_len {
        let mut next = Vec::new();
        for prefix in &frontier {
            for terminal in 0..terminals {
                let mut sequence = prefix.clone();
                sequence.push(terminal);
                next.push(sequence);
            }
        }
        out.extend(next.iter().cloned());
        frontier = next;
    }
    out
}

fn tokens_for(grammar: &Grammar, sequence: &[usize]) -> Vec<Token> {
    sequence
        .iter()
        .enumerate()
        .map(|(index, terminal)| {
            let text = match grammar.terminal(*terminal).map(|t| &t.pattern) {
                Some(TerminalPattern::Literal(text)) => text.clone(),
                _ => format!("t{terminal}"),
            };
            Token::new(*terminal, text, braid_grammar::Span::new(index, index + 1))
        })
        .collect()
}

fn compare_reference(grammar: &Grammar, max_len: usize) -> usize {
    let language = reference_language(grammar, max_len);
    assert!(!language.is_empty(), "reference language is empty");
    let all = all_terminal_sequences(grammar.terminals.len(), max_len);
    for sequence in all {
        let tokens = tokens_for(grammar, &sequence);
        let accepted = accepts(grammar, &tokens, EarleyLimits::default())
            .unwrap_or_else(|e| panic!("Earley error for {sequence:?}: {e}"));
        let expected = language.contains(&sequence);
        assert_eq!(
            accepted, expected,
            "sequence {sequence:?} accepted={accepted} but reference={expected}"
        );
    }
    language.len()
}

#[test]
fn earley_matches_a_finite_reference_language_for_expression_grammars() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token PLUS \"+\"\n%token LP \"(\"\n%token RP \")\"\ne : N | N PLUS e | LP e RP ;",
    )
    .unwrap();
    let language = reference_language(&grammar, 5);
    let num = grammar.terminals.iter().find(|t| t.name == "N").unwrap().index;
    let plus = grammar.terminals.iter().find(|t| t.name == "PLUS").unwrap().index;
    let lp = grammar.terminals.iter().find(|t| t.name == "LP").unwrap().index;
    let rp = grammar.terminals.iter().find(|t| t.name == "RP").unwrap().index;
    assert!(language.contains(&vec![num, plus, num, plus, num]));
    assert!(language.contains(&vec![lp, num, plus, num, rp]));
    let count = compare_reference(&grammar, 5);
    assert!(count >= 5, "reference language too small: {count}");
}

#[test]
fn earley_matches_reference_for_nullable_lists() {
    let grammar = Grammar::parse("%token ID /[a-z]+/\nlist : | ID list ;").unwrap();
    let count = compare_reference(&grammar, 4);
    assert_eq!(count, 5);
}

#[test]
fn earley_matches_reference_for_independent_nullables() {
    let grammar = Grammar::parse(
        "%token A \"a\"\n%token B \"b\"\ns : x y ;\nx : A | ;\ny : B | ;",
    )
    .unwrap();
    let count = compare_reference(&grammar, 3);
    assert_eq!(count, 4);
}

#[test]
fn earley_matches_reference_for_two_operator_grammar() {
    let grammar = Grammar::parse(
        "%token N /[0-9]/\n%token PLUS \"+\"\n%token STAR \"*\"\ne : N | N PLUS e | N STAR e ;",
    )
    .unwrap();
    let count = compare_reference(&grammar, 5);
    assert!(count >= 5, "reference language too small: {count}");
}

#[test]
fn reference_sequences_are_subset_of_accepted_sequences() {
    let grammar = Grammar::parse(
        "%token A \"a\"\n%token B \"b\"\ns : A | A B | A s B ;",
    )
    .unwrap();
    let language = reference_language(&grammar, 4);
    for sequence in &language {
        let tokens = tokens_for(&grammar, sequence);
        assert!(
            accepts(&grammar, &tokens, EarleyLimits::default()).unwrap(),
            "reference sequence rejected by Earley: {sequence:?}"
        );
    }
}

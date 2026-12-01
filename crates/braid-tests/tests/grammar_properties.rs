//! Scanner and grammar model invariants over the 100-grammar suite.

mod common;

use braid_grammar::{Grammar, Symbol, TerminalPattern};

#[test]
fn significant_tokens_and_ignored_spans_cover_every_clean_input() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let result = grammar.tokenize(input);
            assert!(result.ok(), "{} {input:?}: {:?}", case.name, result.errors);
            let mut spans: Vec<(usize, usize, bool)> = result
                .tokens
                .iter()
                .map(|t| (t.span.start, t.span.end, true))
                .chain(result.ignored.iter().map(|s| (s.start, s.end, false)))
                .collect();
            spans.sort_unstable();
            let mut cursor = 0usize;
            for (start, end, is_token) in &spans {
                assert_eq!(*start, cursor, "{} gap/overlap in {input:?}", case.name);
                assert!(*end > *start, "{} zero-width span in {input:?}", case.name);
                assert!(*end <= input.len());
                assert!(input.is_char_boundary(*start));
                assert!(input.is_char_boundary(*end));
                let _ = is_token;
                cursor = *end;
            }
            assert_eq!(cursor, input.len(), "{} trailing bytes in {input:?}", case.name);
            assert_eq!(result.input_len, input.len());
            assert!(!result.truncated);
        }
    }
}

#[test]
fn token_texts_are_exact_slices_and_match_their_terminal_pattern() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        for input in &case.positives {
            let result = grammar.tokenize(input);
            for token in &result.tokens {
                assert_eq!(
                    &input[token.span.start..token.span.end],
                    token.text.as_str(),
                    "{} slice mismatch",
                    case.name
                );
                let terminal = grammar.terminal(token.terminal).expect("terminal");
                let matches = match &terminal.pattern {
                    TerminalPattern::Literal(text) => text == &token.text,
                    TerminalPattern::Regex(regex) => regex.matches_full(&token.text),
                };
                assert!(
                    matches,
                    "{} token {:?} does not fully match terminal {}",
                    case.name, token.text, terminal.name
                );
            }
            for span in &result.ignored {
                let text = &input[span.start..span.end];
                let matched = grammar
                    .terminals
                    .iter()
                    .filter(|t| t.ignored)
                    .any(|terminal| match &terminal.pattern {
                        TerminalPattern::Literal(literal) => literal == text,
                        TerminalPattern::Regex(regex) => regex.matches_full(text),
                    });
                assert!(matched, "{} ignored span {:?} matches no ignore", case.name, text);
            }
        }
    }
}

#[test]
fn production_and_rule_indices_are_coherent() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        assert_eq!(
            grammar.rules.len(),
            grammar.nonterminals.len(),
            "{}",
            case.name
        );
        for production in &grammar.productions {
            assert!(production.lhs < grammar.nonterminals.len());
            assert!(grammar.productions_for(production.lhs).contains(&production.id));
            for symbol in &production.rhs {
                match symbol {
                    Symbol::Terminal(t) => assert!(*t < grammar.terminals.len()),
                    Symbol::Nonterminal(n) => assert!(*n < grammar.nonterminals.len()),
                }
            }
        }
        for (nonterminal, productions) in grammar.rules.iter().enumerate() {
            for production in productions {
                assert_eq!(grammar.productions[*production].lhs, nonterminal);
            }
        }
    }
}

#[test]
fn analysis_sets_use_valid_terminals_only() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let nullable = grammar.nullable_nonterminals();
        let productive = grammar.productive_nonterminals();
        let reachable = grammar.reachable_nonterminals();
        let first = grammar.first_sets(&nullable);
        assert_eq!(first.len(), grammar.nonterminals.len());
        for set in &first {
            for terminal in set {
                assert!(*terminal < grammar.terminals.len());
            }
        }
        assert!(nullable.len() == productive.len());
        assert!(nullable.len() == reachable.len());
        assert!(reachable[grammar.start]);
        assert!(productive[grammar.start]);
        assert_eq!(grammar.summary(), Grammar::parse(&case.grammar).unwrap().summary());
    }
}

#[test]
fn positions_and_names_round_trip() {
    for case in common::all_cases().into_iter().take(20) {
        let grammar = common::compile(&case);
        for terminal in &grammar.terminals {
            assert_eq!(grammar.terminal_index(&terminal.name), Some(terminal.index));
        }
        for nonterminal in &grammar.nonterminals {
            assert_eq!(
                grammar.nonterminal_index(&nonterminal.name),
                Some(nonterminal.index)
            );
        }
        assert_eq!(grammar.start, 0);
    }
}

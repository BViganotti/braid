//! LALR table structural invariants.

mod common;

use braid_lalr::{Action, ConflictKind, build_default, production_len};

#[test]
fn every_table_has_coherent_dimensions_and_targets() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        let terminals = grammar.terminals.len() + 1;
        assert_eq!(table.actions.len(), table.states.len(), "{}", case.name);
        assert_eq!(table.gotos.len(), table.states.len(), "{}", case.name);
        for (state, row) in table.actions.iter().enumerate() {
            assert_eq!(row.len(), terminals, "{} state {state}", case.name);
            for (terminal, cell) in row.iter().enumerate() {
                assert!(!cell.candidates.is_empty() || cell.conflict.is_none());
                if let Some(action) = cell.resolved {
                    assert!(cell.candidates.contains(&action));
                    match action {
                        Action::Shift(target) => assert!(target < table.states.len()),
                        Action::Reduce(production) => {
                            assert!(production < grammar.productions.len());
                            assert!(production_len(&grammar, production) > 0
                                || grammar.productions[production].rhs.is_empty());
                        }
                        Action::Accept => assert_eq!(terminal, table.eof()),
                    }
                }
                if let Some(index) = cell.conflict {
                    let conflict = &table.conflicts[index];
                    assert_eq!(conflict.state, state);
                    assert_eq!(conflict.terminal, terminal);
                    assert_eq!(conflict.actions, cell.candidates);
                }
            }
        }
        for (state, row) in table.gotos.iter().enumerate() {
            assert_eq!(row.len(), grammar.nonterminals.len(), "{} state {state}", case.name);
            for target in row.iter().flatten() {
                assert!(*target < table.states.len());
            }
        }
        let unresolved = table.unresolved_count();
        assert_eq!(unresolved, table.stats.unresolved_conflicts);
        assert_eq!(table.is_clean(), unresolved == 0);
        assert_eq!(table.stats.states, table.states.len());
        assert!(table.stats.canonical_states >= table.stats.states);
        assert_eq!(table.stats.cells, table.states.len() * terminals);
        assert_eq!(table.stats.conflicts, table.conflicts.len());
    }
}

#[test]
fn every_shift_has_a_matching_transition_and_goto() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        for state in &table.states {
            for (symbol, target) in &state.transitions {
                match symbol {
                    braid_grammar::Symbol::Terminal(terminal) => {
                        assert!(
                            table
                                .candidates(state.id, *terminal)
                                .contains(&Action::Shift(*target)),
                            "{} state {} terminal {}",
                            case.name,
                            state.id,
                            terminal
                        );
                    }
                    braid_grammar::Symbol::Nonterminal(nonterminal) => {
                        assert_eq!(
                            table.goto(state.id, *nonterminal),
                            Some(*target),
                            "{}",
                            case.name
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn conflict_resolution_is_consistent_with_cell_contents() {
    for case in common::all_cases() {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        for conflict in &table.conflicts {
            let cell = table.cell(conflict.state, conflict.terminal).unwrap();
            assert_eq!(cell.conflict, Some(conflict_index(&table, conflict)));
            assert!(conflict.actions.len() >= 2);
            assert!(!(conflict.kind == ConflictKind::ReduceReduce && conflict.resolved.is_some()));
            if conflict.resolved.is_some() {
                assert!(!conflict.is_unresolved());
            } else {
                assert!(conflict.is_unresolved());
            }
            assert!(!conflict.explanation.is_empty());
        }
    }
}

fn conflict_index(table: &braid_lalr::LalrTable, target: &braid_lalr::Conflict) -> usize {
    table
        .conflicts
        .iter()
        .position(|c| std::ptr::eq(c, target))
        .expect("conflict identity")
}

#[test]
fn lalr_not_slr_grammar_has_expected_core_states() {
    let grammar = braid_grammar::Grammar::parse(
        r#"
        %token STAR "*"
        %token ID /[a-z]+/
        %token EQ "="
        %ignore WS / +/
        s : l EQ r | r ;
        l : STAR r | ID ;
        r : l ;
        "#,
    )
    .unwrap();
    let table = build_default(&grammar).unwrap();
    assert!(table.is_clean());
    assert!(table.states.len() >= 6);
    for state in &table.states {
        for item in &state.items {
            assert!(item.lookahead <= table.eof());
            assert!(item.production <= table.augmented_production);
        }
    }
    assert!(table
        .states
        .iter()
        .any(|s| s.items.iter().any(|i| i.production == table.augmented_production)));
}

#[test]
fn augmented_production_is_never_a_reduce_target() {
    for case in common::all_cases().into_iter().take(20) {
        let grammar = common::compile(&case);
        let table = build_default(&grammar).unwrap();
        for row in &table.actions {
            for cell in row {
                for action in &cell.candidates {
                    if let Action::Reduce(production) = action {
                        assert_ne!(*production, table.augmented_production);
                        assert!(*production < grammar.productions.len());
                    }
                }
            }
        }
    }
}

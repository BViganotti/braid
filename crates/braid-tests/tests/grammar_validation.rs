//! Grammar diagnostics and name resolution contract.

use braid_grammar::{Diagnostic, Grammar, Severity};

fn errors(source: &str) -> Vec<Diagnostic> {
    Grammar::parse(source).expect_err("grammar should fail")
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<&'static str> {
    diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn duplicate_and_colliding_names_are_errors() {
    assert!(codes(&errors("%token A \"a\"\n%token A \"b\"\ns : A ;")).contains(&"G331"));
    assert!(codes(&errors("%token A \"a\"\n%token B \"a\"\ns : A ;")).contains(&"G332"));
    assert!(codes(&errors("%token s \"a\"\ns : \"b\" ;")).contains(&"G304"));
    assert!(codes(&errors("%start missing\ns : \"a\" ;")).contains(&"G337"));
}

#[test]
fn precedence_reference_errors_are_specific() {
    let e = errors("%token A \"a\"\ns : s A s %prec NOPE | A ;");
    assert!(codes(&e).contains(&"G336"));
    let e = errors("%token A \"a\"\n%left NOPE\ns : A ;");
    assert!(codes(&e).contains(&"G334"));
    let e = errors("%token A \"a\"\n%left A\n%right A\ns : s A s | A ;");
    assert!(codes(&e).contains(&"G333"));
    let e = errors("%token A \"a\"\ns : s A %prec A | A ;");
    assert!(codes(&e).contains(&"G335"));
}

#[test]
fn undefined_symbols_and_ignored_consumption_are_errors() {
    let e = errors("s : missing \"a\" ;");
    assert!(codes(&e).contains(&"G300"));
    assert!(e.iter().find(|d| d.code == "G300").unwrap().hint.is_some());
    let e = errors("%token WS / +/\n%ignore WS2 / +/\ns : WS2 ;");
    assert!(codes(&e).contains(&"G207"));
}

#[test]
fn nullable_terminals_and_start_productivity_are_checked() {
    let e = errors("%token EMPTY \"\"\ns : EMPTY ;");
    assert!(codes(&e).contains(&"G203"));
    let e = errors("s : s ;");
    assert!(codes(&e).contains(&"G204"));
    let e = errors("s : t ;\nt : t ;");
    assert!(codes(&e).contains(&"G204") || codes(&e).contains(&"G206"));
}

#[test]
fn warnings_do_not_prevent_use_but_are_reported() {
    let (grammar, diagnostics) =
        Grammar::parse_with_diagnostics("s : \"a\" ;\nu : \"b\" ;");
    assert!(grammar.is_some());
    assert!(diagnostics.iter().any(|d| d.code == "G205"));
    assert!(diagnostics.iter().any(|d| d.severity == Severity::Warning));
    let (grammar, diagnostics) =
        Grammar::parse_with_diagnostics("s : | ;");
    assert!(grammar.is_some());
    assert!(diagnostics.iter().any(|d| d.code == "G209"));
}

#[test]
fn action_diagnostics_point_at_the_action() {
    let e = errors("%token A \"a\"\ns : A => node(1) ;");
    assert!(codes(&e).contains(&"G110"));
    assert!(Grammar::parse("%token A \"a\"\ns : A => text($1) ;").is_ok());
    let e = errors("%token A \"a\"\ns : s A => text($1) | A ;");
    assert!(codes(&e).contains(&"G113"));
    let e = errors("%token A \"a\"\ns : A => mystery(\"x\") ;");
    assert!(codes(&e).contains(&"G116"));
    let e = errors("%token A \"a\"\ns : A => $2 ;");
    assert!(codes(&e).contains(&"G108"));
}

#[test]
fn repeated_rule_definitions_append_alternatives() {
    let grammar = Grammar::parse("s : \"a\" ;\ns : \"b\" ;").unwrap();
    assert_eq!(grammar.production_count(), 2);
    assert_eq!(grammar.productions_for(grammar.start).len(), 2);
}

#[test]
fn partial_grammar_is_returned_for_the_studio() {
    let (grammar, diagnostics) = Grammar::parse_with_diagnostics("s : missing ;");
    assert!(grammar.is_some());
    assert!(diagnostics.iter().any(|d| d.code == "G300"));
    assert!(!diagnostics.is_empty());
}

#[test]
fn implicit_literals_are_ordered_by_first_use() {
    let grammar = Grammar::parse("s : \"z\" \"a\" \"z\" ;").unwrap();
    assert_eq!(grammar.terminal_count(), 2);
    assert_eq!(grammar.terminals[0].name, "z");
    assert_eq!(grammar.terminals[1].name, "a");
    assert_eq!(grammar.productions[0].rhs[0], grammar.productions[0].rhs[2]);
}

#[test]
fn duplicate_names_and_empty_grammar_have_stable_codes() {
    assert!(codes(&errors("// only a comment")).contains(&"G301"));
    let e = errors("%token A \"a\"\n%token B \"b\"\n%start nope\ns : A ;");
    assert!(codes(&e).contains(&"G337"));
}

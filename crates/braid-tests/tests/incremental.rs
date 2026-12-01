//! Incremental tokenization and cached parse soundness.

mod common;

use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_grammar::Grammar;
use braid_incr::{IncrementalDocument, IncrementalOutcome, IncrementalSession};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(2862933555777941757)
            .wrapping_add(3037000493);
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

fn mutate(rng: &mut Rng, input: &str) -> String {
    let mut chars: Vec<char> = input.chars().collect();
    let edits = 1 + rng.below(3);
    for _ in 0..edits {
        let choice = rng.below(4);
        let pos = if chars.is_empty() { 0 } else { rng.below(chars.len() + 1) };
        match choice {
            0 if !chars.is_empty() => {
                let at = pos.min(chars.len() - 1);
                chars.remove(at);
            }
            1 | 2 => {
                let alphabet = ['a', 'b', '1', '2', '3', ' ', '+', '*', '(', ')', ',', ':', '{', '}', '[', ']'];
                chars.insert(pos, alphabet[rng.below(alphabet.len())]);
            }
            _ => {
                chars.push(' ');
            }
        }
    }
    chars.into_iter().collect()
}

fn assert_session_matches_full(grammar: &Grammar, session: &IncrementalSession<'_>, input: &str, label: &str) {
    let full = grammar.tokenize(input);
    assert_eq!(session.tokens(), full.tokens.as_slice(), "{label}: tokens differ for {input:?}");
    assert_eq!(session.lex_errors().len(), full.errors.len(), "{label}: error count for {input:?}");
    assert_eq!(session.truncated(), full.truncated, "{label}: truncation for {input:?}");
}

#[test]
fn random_edits_match_full_tokenization_across_all_grammars() {
    let mut rng = Rng(0x1234_5678_9abc_def0);
    let mut edits = 0usize;
    for case in common::all_cases().into_iter().take(50) {
        let grammar = common::compile(&case);
        for input in case.positives.iter().take(2) {
            let mut session = IncrementalSession::new(&grammar, input);
            let mut current = input.clone();
            for _ in 0..4 {
                let previous = current.clone();
                current = mutate(&mut rng, &current);
                let update = session.update(&current);
                assert_session_matches_full(&grammar, &session, &current, &case.name);
                assert_eq!(
                    update.stats.changed,
                    current != previous,
                    "changed flag wrong for {:?} -> {:?}",
                    previous,
                    current
                );
                edits += 1;
            }
        }
    }
    assert!(edits >= 300, "only {edits} incremental edits exercised");
}

#[test]
fn incremental_and_full_parses_are_identical() {
    let grammar = Grammar::parse(
        "%token N /[0-9]+/\n%token PLUS \"+\"\n%token STAR \"*\"\n%token LP \"(\"\n%token RP \")\"\n%ignore WS /[ \\t\\n]+/\ne : e PLUS t | t ; t : t STAR f | f ; f : LP e RP | N ;",
    )
    .unwrap();
    let mut doc = IncrementalDocument::new(&grammar, "1 + 2", EarleyLimits::default());
    let edits = [
        "1 + 2 + 3",
        "1 + 23",
        "1 + ",
        "",
        "((1))",
        "1 * 2 + 3",
        "1 + + 2",
        "1 + 2",
    ];
    for input in edits {
        let incremental = doc.reparse(input);
        let tokens = grammar.tokenize(input).tokens;
        let full = earley_parse(&grammar, &tokens, EarleyLimits::default());
        match (&incremental.outcome, full) {
            (IncrementalOutcome::Accepted { tree, .. }, Ok(full)) => {
                assert_eq!(tree, &full.tree, "tree mismatch for {input:?}");
            }
            (IncrementalOutcome::Rejected { .. }, Err(_)) => {}
            (left, right) => panic!("disagreement for {input:?}: {left:?} vs {right:?}"),
        }
    }
}

#[test]
fn unchanged_input_reuses_the_cached_parse() {
    let grammar = Grammar::parse("%token N /[0-9]+/\ne : N ;").unwrap();
    let mut doc = IncrementalDocument::new(&grammar, "1", EarleyLimits::default());
    assert_eq!(doc.full_parses(), 1);
    let result = doc.reparse("1");
    assert!(result.reused_parse);
    assert_eq!(doc.full_parses(), 1);
    let result = doc.reparse("2");
    assert!(!result.reused_parse);
    assert_eq!(doc.full_parses(), 2);
}

#[test]
fn edits_inside_comments_and_strings_are_sound() {
    let grammar = Grammar::parse(
        r#"
        %token ID /[a-z]+/
        %token STRING /"([^"\\]|\\.)*"/
        %ignore WS /[ \t\n]+/
        %ignore COMMENT /\/\/[^\n]*/
        s : ID | STRING | s ID ;
        "#,
    )
    .unwrap();
    let mut session = IncrementalSession::new(&grammar, "a // a comment\nb \"x\"");
    for input in [
        "a // a commentX\nb \"x\"",
        "a // a comment\nb \"xy\"",
        "a // a comment\nb \"x\\\"y\"",
        "a\nb \"x\"",
        "\"x\"",
    ] {
        session.update(input);
        assert_session_matches_full(&grammar, &session, input, "comment/string");
    }
}

#[test]
fn edits_at_the_start_force_a_sound_full_relex() {
    let grammar = Grammar::parse(
        "%token ID /[a-z]+/\n%token NUM /[0-9]+/\n%token PLUS \"+\"\n%ignore WS / +/\ns : s PLUS ID | ID | NUM ;",
    )
    .unwrap();
    let mut session = IncrementalSession::new(&grammar, "abc + def");
    let update = session.update("xbc + def");
    assert!(update.stats.prefix_bytes <= 1);
    assert_session_matches_full(&grammar, &session, "xbc + def", "start edit");
    let update = session.update("a1bc + def");
    assert!(update.stats.full_relex || update.stats.reused_prefix_tokens <= 1);
    assert_session_matches_full(&grammar, &session, "a1bc + def", "merge edit");
}

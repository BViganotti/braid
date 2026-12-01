//! 1,000 malformed inputs must fail cleanly, and malformed grammars must not
//! panic any stage of the pipeline.

use braid_earley::{EarleyError, EarleyLimits, parse as earley_parse};
use braid_grammar::{Grammar, LexLimits};
use braid_incr::{recover_default, recover};
use braid_lalr::{ParseLimits, build, parse as lalr_parse, TableLimits};

const CALC: &str = r#"
%token NUM /[0-9]+/
%token PLUS "+"
%token STAR "*"
%token LP "("
%token RP ")"
%ignore WS /[ \t\r\n]+/
e : e PLUS t | t ;
t : t STAR f | f ;
f : LP e RP | NUM ;
"#;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[(self.next() as usize) % items.len()]
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

#[test]
fn one_thousand_malformed_inputs_fail_cleanly() {
    let grammar = Grammar::parse(CALC).unwrap();
    let table = build(&grammar, TableLimits::default()).unwrap();
    assert!(table.is_clean());
    let pieces = ["1", "2", "3", "+", "*", "(", ")"];
    let mut rng = Rng(0x5eed_cafe_f00d_1234);
    let mut recovered = 0usize;
    for case in 0..1000 {
        let count = 1 + rng.below(8);
        let mut input = String::new();
        for _ in 0..count {
            input.push_str(rng.pick(&pieces));
            input.push(' ');
        }
        // A trailing binary operator can never be completed by this grammar.
        input.push_str("+");
        let lexed = grammar.tokenize(&input);
        assert!(lexed.ok(), "case {case}: unexpected lex error for {input:?}");
        match earley_parse(&grammar, &lexed.tokens, EarleyLimits::default()) {
            Err(EarleyError::NoParse(_)) => {}
            other => panic!("case {case}: expected NoParse for {input:?}, got {other:?}"),
        }
        assert!(
            lalr_parse(&grammar, &table, &lexed.tokens, ParseLimits::default()).is_err(),
            "case {case}: LALR accepted {input:?}"
        );
        let repair = recover_default(&grammar, &lexed.tokens);
        if repair.recovered {
            recovered += 1;
            assert!(!repair.edits.is_empty(), "case {case}: recovered with no edits");
            let repaired = earley_parse(&grammar, &repair.tokens, EarleyLimits::default())
                .unwrap_or_else(|e| panic!("case {case}: fake recovery: {e}"));
            let mut indices = Vec::new();
            repaired.tree.token_indices(&mut indices);
            assert_eq!(indices, (0..repair.tokens.len()).collect::<Vec<_>>());
        } else {
            assert!(repair.diagnostics.iter().any(|d| d.code == "R020"));
        }
    }
    // Recovery is bounded and must not claim that every malformed string is
    // fixable. Some are, some are not; neither result may be fabricated.
    assert!(recovered > 0, "recovery never succeeded on 1000 malformed inputs");
}

#[test]
fn one_thousand_random_grammar_strings_do_not_panic() {
    let alphabet: Vec<char> = "%:;|=>()$,./[]*+?\\\"' abcdefghijklmnopqrstuvwxyz0123456789\n\t"
        .chars()
        .collect();
    let mut rng = Rng(0xdead_beef_1234_5678);
    let mut compiled = 0usize;
    for case in 0..1000 {
        let len = 1 + rng.below(120);
        let mut source = String::with_capacity(len);
        for _ in 0..len {
            source.push(alphabet[rng.below(alphabet.len())]);
        }
        let (grammar, _diagnostics) = Grammar::parse_with_diagnostics(&source);
        let Some(grammar) = grammar else {
            continue;
        };
        compiled += 1;
        let table = build(&grammar, TableLimits::small());
        let input = "abc 123 + ( )";
        let lexed = grammar.tokenize_with_limits(input, LexLimits::small());
        let _ = earley_parse(&grammar, &lexed.tokens, EarleyLimits::small());
        if let Ok(table) = table {
            let _ = lalr_parse(&grammar, &table, &lexed.tokens, ParseLimits::small());
        }
        let _ = recover(
            &grammar,
            &lexed.tokens,
            braid_incr::RecoveryOptions {
                max_edits: 1,
                max_candidates: 2,
                max_attempts: 6,
                earley: EarleyLimits::small(),
            },
        );
        if case % 250 == 0 {
            assert!(grammar.terminal_count() <= 1024);
        }
    }
    assert!(compiled > 0, "random generator never produced a partial grammar");
}

#[test]
fn oversized_input_is_truncated_not_accepted_silently() {
    let grammar = Grammar::parse(CALC).unwrap();
    let input = "1 + ".repeat(20_000);
    let lexed = grammar.tokenize_with_limits(
        &input,
        LexLimits {
            max_input_bytes: 4096,
            max_tokens: 128,
            max_errors: 2,
        },
    );
    assert!(lexed.truncated);
    assert!(lexed.has_errors());
    if let Ok(result) = earley_parse(&grammar, &lexed.tokens, EarleyLimits::default()) {
        let mut indices = Vec::new();
        result.tree.token_indices(&mut indices);
        assert!(indices.len() <= 128);
    }
}

#[test]
fn deeply_nested_input_hits_a_limit_instead_of_the_stack() {
    let grammar = Grammar::parse(
        "%token LP \"(\"\n%token RP \")\"\n%token N /[0-9]+/\ne : LP e RP | N ;",
    )
    .unwrap();
    let depth = 3_000;
    let mut input = "(".repeat(depth);
    input.push('1');
    input.push_str(&")".repeat(depth));
    let lexed = grammar.tokenize(&input);
    let limits = EarleyLimits {
        max_tree_depth: 128,
        ..EarleyLimits::default()
    };
    match earley_parse(&grammar, &lexed.tokens, limits) {
        Err(EarleyError::Limit { .. }) => {}
        Ok(result) => {
            let mut indices = Vec::new();
            result.tree.token_indices(&mut indices);
            assert_eq!(indices.len(), lexed.tokens.len());
            assert!(result.tree.depth() <= 129);
        }
        Err(other) => panic!("unexpected error: {other}"),
    }
}

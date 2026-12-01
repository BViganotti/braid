//! Deterministic fuzzing without external crates or libFuzzer.
//!
//! The fuzzer mutates valid grammars and random inputs, then exercises the full
//! headless pipeline. A panic is a test failure. Structural invariants are
//! checked after every iteration, so "no panic" is not the only property.

use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, accepts, parse as earley_parse};
use braid_grammar::{Grammar, LexLimits};
use braid_incr::{RecoveryOptions, IncrementalSession, recover};
use braid_lalr::{ParseLimits, TableLimits, build as build_table, parse as lalr_parse};

const TEMPLATES: &[&str] = &[
    r#"
    %token N /[0-9]+/
    %token PLUS "+"
    %token STAR "*"
    %token LP "("
    %token RP ")"
    %ignore WS /[ \t\n]+/
    e : e PLUS t | t ;
    t : t STAR f | f ;
    f : LP e RP | N ;
    "#,
    r#"
    %token ID /[a-z]+/
    %token COMMA ","
    %token OPEN "["
    %token CLOSE "]"
    %ignore WS / +/
    list : OPEN CLOSE | OPEN items CLOSE ;
    items : ID | items COMMA ID ;
    "#,
    r#"
    %token ID /[a-z]+/
    %token NUM /[0-9]+/
    %token COLON ":"
    %token LBRACE "{"
    %token RBRACE "}"
    %token COMMA ","
    %ignore WS / +/
    value : ID | NUM | LBRACE fields RBRACE ;
    fields : ID COLON value | fields COMMA ID COLON value ;
    "#,
    r#"
    %token N /[0-9]+/
    %token PLUS "+"
    %ignore WS / +/
    e : e PLUS e | N ;
    "#,
    r#"
    %token A "a"
    %token B "b"
    s : x B ;
    x : A | ;
    "#,
    r#"
    %token IF "if"
    %token THEN "then"
    %token ELSE "else"
    %token OTHER "other"
    %ignore WS / +/
    stmt : IF expr THEN stmt | IF expr THEN stmt ELSE stmt | OTHER ;
    expr : OTHER ;
    "#,
];

const INPUT_ALPHABET: &[char] = &[
    'a', 'b', '1', '2', '3', ' ', '\n', '+', '*', '(', ')', '[', ']', '{', '}', ',', ':', ';',
    '"', '/', '@', '\\',
];

const GRAMMAR_ALPHABET: &[char] = &[
    '%', ':', ';', '|', '=', '>', '(', ')', '$', ',', '.', '/', '[', ']', '*', '+', '?', '\\',
    '"', '\'', ' ', '\n', '\t', 'a', 'b', 'c', 'x', 'y', '1', '2', '0', '-', '_', '{', '}',
];

#[derive(Debug)]
pub struct FuzzReport {
    pub iterations: usize,
    pub grammars_parsed: usize,
    pub grammars_compiled: usize,
    pub tables_built: usize,
    pub earley_accepted: usize,
    pub earley_rejected: usize,
    pub lalr_accepted: usize,
    pub recovered: usize,
    pub incremental_checks: usize,
    pub seeds: Vec<u64>,
}

#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n.max(1)
    }

    pub fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn pick_char(&mut self, alphabet: &[char]) -> char {
        alphabet[self.below(alphabet.len())]
    }
}

fn mutate(rng: &mut Rng, source: &str) -> String {
    let mut chars: Vec<char> = source.chars().collect();
    let edits = 1 + rng.below(8);
    for _ in 0..edits {
        match rng.below(3) {
            0 if !chars.is_empty() => {
                let at = rng.below(chars.len());
                chars.remove(at);
            }
            1 => {
                let at = rng.below(chars.len() + 1);
                chars.insert(at, rng.pick_char(GRAMMAR_ALPHABET));
            }
            _ if !chars.is_empty() => {
                let at = rng.below(chars.len());
                chars[at] = rng.pick_char(GRAMMAR_ALPHABET);
            }
            _ => {}
        }
    }
    chars.into_iter().collect()
}

fn random_input(rng: &mut Rng) -> String {
    let len = 1 + rng.below(120);
    let mut text = String::with_capacity(len);
    for _ in 0..len {
        text.push(rng.pick_char(INPUT_ALPHABET));
    }
    text
}

fn random_grammar(rng: &mut Rng) -> String {
    let choice = rng.below(10);
    if choice < 4 {
        let len = 1 + rng.below(160);
        let mut text = String::with_capacity(len);
        for _ in 0..len {
            text.push(rng.pick_char(GRAMMAR_ALPHABET));
        }
        text
    } else {
        let template = rng.pick(TEMPLATES);
        mutate(rng, template)
    }
}

/// Runs one fuzz iteration and checks structural invariants.
pub fn fuzz_grammar_iteration(rng: &mut Rng, report: &mut FuzzReport) {
    let source = random_grammar(rng);
    report.grammars_parsed += 1;
    let (grammar, _diagnostics) = Grammar::parse_with_diagnostics(&source);
    let Some(grammar) = grammar else {
        return;
    };
    report.grammars_compiled += 1;
    let token_limits = LexLimits {
        max_input_bytes: 4096,
        max_tokens: 512,
        max_errors: 8,
    };
    let input = random_input(rng);
    let lexed = grammar.tokenize_with_limits(&input, token_limits);
    let earley_limits = EarleyLimits::small();
    let earley = earley_parse(&grammar, &lexed.tokens, earley_limits);
    match &earley {
        Ok(result) => {
            report.earley_accepted += 1;
            let ast = AstBuilder::new(&grammar).build_with_tokens(&result.tree, &lexed.tokens);
            if let Ok(ast) = ast {
                let reconstructed = braid_ast::reconstruct(&ast);
                assert!(
                    reconstructed.len() <= lexed.tokens.iter().map(|t| t.text.len()).sum::<usize>(),
                    "AST reconstruction grew the token text"
                );
            }
            let mut indices = Vec::new();
            result.tree.token_indices(&mut indices);
            assert!(
                indices.iter().all(|index| *index < lexed.tokens.len()),
                "tree references an out-of-range token"
            );
        }
        Err(_) => report.earley_rejected += 1,
    }
    let table = build_table(
        &grammar,
        TableLimits {
            max_canonical_states: 64,
            max_items_per_state: 512,
            max_cells: 8_000,
        },
    );
    if let Ok(table) = &table {
        report.tables_built += 1;
        let lalr = lalr_parse(&grammar, table, &lexed.tokens, ParseLimits::small());
        if lalr.is_ok() {
            report.lalr_accepted += 1;
        }
        if table.is_clean() {
            let agreed = earley.is_ok() == lalr.is_ok();
            assert!(
                agreed,
                "clean LALR table disagreed with Earley for input {:?}",
                input
            );
        }
    }
    if earley.is_err() {
        let repair = recover(
            &grammar,
            &lexed.tokens,
            RecoveryOptions {
                max_edits: 2,
                max_candidates: 4,
                max_attempts: 12,
                earley: earley_limits,
            },
        );
        if repair.recovered {
            report.recovered += 1;
            assert!(
                accepts(&grammar, &repair.tokens, earley_limits).unwrap_or(false),
                "recovery claimed success without a parse"
            );
        }
    }
    // Keep the accepts function exercised independently of parse.
    let _ = accepts(&grammar, &lexed.tokens, earley_limits);
}

/// Checks incremental tokenization against a full scan after random edits.
pub fn fuzz_incremental_iteration(rng: &mut Rng, report: &mut FuzzReport) {
    let grammar = match Grammar::parse(TEMPLATES[rng.below(TEMPLATES.len())]) {
        Ok(grammar) => grammar,
        Err(_) => return,
    };
    let mut input = random_input(rng);
    let mut session = IncrementalSession::with_limits(
        &grammar,
        &input,
        LexLimits {
            max_input_bytes: 4096,
            max_tokens: 512,
            max_errors: 8,
        },
    );
    for _ in 0..3 {
        let next = mutate(rng, &input);
        session.update(&next);
        let full = grammar.tokenize_with_limits(
            &next,
            LexLimits {
                max_input_bytes: 4096,
                max_tokens: 512,
                max_errors: 8,
            },
        );
        assert_eq!(session.tokens(), full.tokens.as_slice(), "incremental token mismatch");
        assert_eq!(session.truncated(), full.truncated);
        assert_eq!(session.lex_errors().len(), full.errors.len());
        report.incremental_checks += 1;
        input = next;
    }
}

/// Runs a deterministic campaign.
pub fn run(iterations: usize, seed: u64) -> FuzzReport {
    let mut rng = Rng::new(seed);
    let mut report = FuzzReport {
        iterations,
        grammars_parsed: 0,
        grammars_compiled: 0,
        tables_built: 0,
        earley_accepted: 0,
        earley_rejected: 0,
        lalr_accepted: 0,
        recovered: 0,
        incremental_checks: 0,
        seeds: vec![seed],
    };
    for iteration in 0..iterations {
        if iteration % 5 == 4 {
            fuzz_incremental_iteration(&mut rng, &mut report);
        } else {
            fuzz_grammar_iteration(&mut rng, &mut report);
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_campaign_holds_invariants() {
        let report = run(3_000, 0x1234_5678_9abc_def0);
        assert_eq!(report.iterations, 3_000);
        assert!(report.grammars_compiled > 50, "{report:?}");
        assert!(report.earley_accepted > 0, "{report:?}");
        assert!(report.earley_rejected > 0, "{report:?}");
        assert!(report.incremental_checks > 100, "{report:?}");
    }

    #[test]
    fn campaigns_are_deterministic() {
        let a = run(500, 42);
        let b = run(500, 42);
        assert_eq!(
            (
                a.grammars_parsed,
                a.earley_accepted,
                a.lalr_accepted,
                a.recovered,
                a.incremental_checks
            ),
            (
                b.grammars_parsed,
                b.earley_accepted,
                b.lalr_accepted,
                b.recovered,
                b.incremental_checks
            )
        );
        let c = run(500, 43);
        assert_ne!(a.earley_accepted, c.earley_accepted);
    }
}

//! Real, measured micro-benchmarks. Numbers are wall-clock measurements from
//! the current machine, not claims about other hardware.

use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, parse as earley_parse};
use braid_grammar::Grammar;
use braid_incr::IncrementalSession;
use braid_lalr::{ParseLimits, TableLimits, build as build_table, parse as lalr_parse};
use std::hint::black_box;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct BenchResult {
    pub name: String,
    pub iterations: usize,
    pub total_ns: u128,
    pub ns_per_op: f64,
    pub detail: String,
}

pub fn measure(
    name: &str,
    iterations: usize,
    detail: impl Into<String>,
    mut body: impl FnMut(),
) -> BenchResult {
    // Warmup, then measure.
    black_box(&mut body);
    let start = Instant::now();
    for _ in 0..iterations {
        body();
    }
    let total_ns = start.elapsed().as_nanos();
    BenchResult {
        name: name.to_string(),
        iterations,
        total_ns,
        ns_per_op: total_ns as f64 / iterations.max(1) as f64,
        detail: detail.into(),
    }
}

pub const LAYERED: &str = r#"
grammar Bench;
%token NUM /[0-9]+/
%token PLUS "+"
%token STAR "*"
%token LP "("
%token RP ")"
%ignore WS / +/
expr : expr PLUS term | term ;
term : term STAR atom | atom ;
atom : LP expr RP | NUM ;
"#;

fn expression(terms: usize) -> String {
    let mut text = String::new();
    for index in 0..terms {
        if index > 0 {
            text.push_str(if index % 3 == 0 { " * " } else { " + " });
        }
        text.push_str(&(index % 97 + 1).to_string());
    }
    text
}

fn json_input(items: usize) -> String {
    let mut text = String::from("{\"items\":[");
    for index in 0..items {
        if index > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            "{{\"id\":{index},\"name\":\"item{index}\",\"ok\":true,\"tags\":[\"a\",\"b\"]}}"
        ));
    }
    text.push_str("]}");
    text
}

pub fn run(quick: bool) -> Vec<BenchResult> {
    let scale = if quick { 5 } else { 1 };
    let mut results = Vec::new();
    let calc_src = braid_studio::EXAMPLES
        .iter()
        .find(|e| e.id == "calc")
        .map(|e| e.grammar)
        .unwrap_or(LAYERED);
    let json_src = braid_studio::EXAMPLES
        .iter()
        .find(|e| e.id == "json")
        .map(|e| e.grammar)
        .unwrap_or(LAYERED);
    let layered = Grammar::parse(LAYERED).expect("layered grammar");
    let json = Grammar::parse(json_src).expect("json grammar");
    let expr = expression(if quick { 80 } else { 200 });
    let expr_tokens = layered.tokenize(&expr).tokens;
    let json_text = json_input(if quick { 60 } else { 300 });
    let json_tokens = json.tokenize(&json_text).tokens;

    results.push(measure(
        "grammar/compile-calc",
        500 / scale,
        format!("{} bytes", calc_src.len()),
        || {
            black_box(Grammar::parse(calc_src).expect("grammar"));
        },
    ));
    results.push(measure(
        "grammar/compile-json",
        500 / scale,
        format!("{} bytes", json_src.len()),
        || {
            black_box(Grammar::parse(json_src).expect("grammar"));
        },
    ));
    results.push(measure(
        "scan/layered-expression",
        2000 / scale,
        format!("{} tokens", expr_tokens.len()),
        || {
            black_box(layered.tokenize(&expr));
        },
    ));
    results.push(measure(
        "scan/json",
        2000 / scale,
        format!("{} tokens, {} bytes", json_tokens.len(), json_text.len()),
        || {
            black_box(json.tokenize(&json_text));
        },
    ));
    let table = build_table(&layered, TableLimits::default()).expect("table");
    results.push(measure(
        "earley/parse-layered-expression",
        500 / scale,
        format!("{} tokens", expr_tokens.len()),
        || {
            black_box(earley_parse(&layered, &expr_tokens, EarleyLimits::default()).expect("parse"));
        },
    ));
    results.push(measure(
        "lalr/build-layered",
        500 / scale,
        format!("{} states", table.states.len()),
        || {
            black_box(build_table(&layered, TableLimits::default()).expect("table"));
        },
    ));
    results.push(measure(
        "lalr/parse-layered-expression",
        1000 / scale,
        format!("{} tokens", expr_tokens.len()),
        || {
            black_box(lalr_parse(&layered, &table, &expr_tokens, ParseLimits::default()).expect("parse"));
        },
    ));
    let parsed_json = earley_parse(&json, &json_tokens, EarleyLimits::default()).expect("json parse");
    results.push(measure(
        "ast/build+json",
        500 / scale,
        format!("{} tokens", json_tokens.len()),
        || {
            let ast = AstBuilder::new(&json)
                .build_with_tokens(&parsed_json.tree, &json_tokens)
                .expect("ast");
            black_box(ast.to_json());
        },
    ));
    let mut input = json_text.clone();
    let mut session = IncrementalSession::new(&json, &input);
    let mut appended = false;
    results.push(measure(
        "incremental/small-tail-edit",
        2000 / scale,
        format!("{} bytes", input.len()),
        || {
            appended = !appended;
            if appended {
                input.push(' ');
            } else {
                input.pop();
            }
            black_box(session.update(&input));
        },
    ));
    results
}

pub fn format_table(results: &[BenchResult]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<38} {:>10} {:>14}  {}\n",
        "benchmark", "iters", "ns/op", "detail"
    ));
    out.push_str(&"-".repeat(92));
    out.push('\n');
    for result in results {
        out.push_str(&format!(
            "{:<38} {:>10} {:>14.0}  {}\n",
            result.name, result.iterations, result.ns_per_op, result.detail
        ));
    }
    out
}

pub fn format_json(results: &[BenchResult]) -> String {
    let rows: Vec<String> = results
        .iter()
        .map(|r| {
            format!(
                "{{\"name\":\"{}\",\"iterations\":{},\"total_ns\":{},\"ns_per_op\":{:.3},\"detail\":\"{}\"}}",
                r.name, r.iterations, r.total_ns, r.ns_per_op, r.detail
            )
        })
        .collect();
    format!("{{\"results\":[{}]}}", rows.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_benchmarks_are_real_and_populated() {
        let results = run(true);
        assert!(results.len() >= 9);
        for result in &results {
            assert!(result.iterations > 0, "{}", result.name);
            assert!(result.ns_per_op > 0.0, "{}", result.name);
            assert!(result.total_ns > 0, "{}", result.name);
            assert!(!result.detail.is_empty());
        }
        assert!(format_table(&results).contains("earley"));
        assert!(format_json(&results).contains("ns_per_op"));
    }
}

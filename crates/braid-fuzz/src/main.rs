//! Command-line fuzz runner. The fuzzer is deterministic and standard-library
//! only; a failure is a panic (and therefore a nonzero exit).

use braid_fuzz::run;

fn main() {
    let mut iterations = 2_000usize;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--iterations" | "-n" => {
                if let Some(value) = args.next() {
                    iterations = value.parse().unwrap_or_else(|_| {
                        eprintln!("braid-fuzz: invalid iteration count `{value}`");
                        std::process::exit(2);
                    });
                }
            }
            "--seed" => {
                if let Some(value) = args.next() {
                    seed = value.parse().unwrap_or_else(|_| {
                        eprintln!("braid-fuzz: invalid seed `{value}`");
                        std::process::exit(2);
                    });
                }
            }
            "--help" | "-h" => {
                println!("braid-fuzz [--iterations N] [--seed N]");
                return;
            }
            other => {
                eprintln!("braid-fuzz: unknown argument `{other}`");
                std::process::exit(2);
            }
        }
    }
    let report = run(iterations, seed);
    println!(
        "{{\"iterations\":{},\"grammars_compiled\":{},\"tables_built\":{},\"earley_accepted\":{},\"earley_rejected\":{},\"lalr_accepted\":{},\"recovered\":{},\"incremental_checks\":{}}}",
        report.iterations,
        report.grammars_compiled,
        report.tables_built,
        report.earley_accepted,
        report.earley_rejected,
        report.lalr_accepted,
        report.recovered,
        report.incremental_checks
    );
}

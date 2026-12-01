//! Braid benchmark runner. Measures the real pipeline in release builds.

use braid_bench::{format_json, format_table, run};

fn main() {
    let mut quick = false;
    let mut json = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--quick" => quick = true,
            "--json" => json = true,
            "--help" | "-h" => {
                println!("braid-bench [--quick] [--json]");
                return;
            }
            other => {
                eprintln!("braid-bench: unknown argument `{other}`");
                std::process::exit(2);
            }
        }
    }
    let results = run(quick);
    if json {
        println!("{}", format_json(&results));
    } else {
        println!("Braid benchmarks (wall clock, this machine)");
        println!("{}", format_table(&results));
        println!(
            "Host: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
    }
}

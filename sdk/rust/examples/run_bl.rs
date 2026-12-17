//! Runs a BioLang script in a session of this crate, for the correctness
//! tasks (benchmarks/correctness/validate_sdks.py --sdk rust): what the
//! script prints goes to stdout; an error goes to stderr, with exit code 1.
//!
//!     cargo run -p biolang --example run_bl -- script.bl

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("usage: run_bl <script.bl>");
        return ExitCode::from(2);
    };
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(e) => {
            eprintln!("{path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = biolang::Session::new().and_then(|bl| bl.eval(&source));
    match result {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

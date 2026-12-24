//! Workspace verification and studio recording tasks for `kerm`.
//!
//! Run via `cargo xtask <subcommand>`:
//! - `boundaries` — enforce the 4-layer workspace architecture and `xtask` isolation.
//! - `release-plz` — enforce `release-plz.toml` parity with workspace product crates.
//! - `check` — run all workspace verification tasks.
//! - `studio` — validate and record VHS visual docs and Remotion showcase tapes.

mod boundaries;
mod metadata;
mod release_plz;
mod studio;

use std::process::ExitCode;

const USAGE: &str = "\
Usage: cargo xtask <command>

Commands:
  boundaries   Validate 4-layer workspace boundaries and xtask isolation
  release-plz  Validate release-plz.toml parity with workspace crates
  check        Run all workspace checks (boundaries + release-plz)
  studio       Validate or record studio VHS tapes (`cargo xtask studio --help`)";

fn run_all_checks() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(err) = boundaries::check_boundaries() {
        errors.push(err);
    }
    if let Err(err) = release_plz::check_release_plz() {
        errors.push(err);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n\n"))
    }
}

fn dispatch(args: &[&str]) -> Result<(), String> {
    match args {
        ["boundaries"] => boundaries::check_boundaries(),
        ["release-plz"] => release_plz::check_release_plz(),
        ["check"] => run_all_checks(),
        ["studio", rest @ ..] => studio::run(rest),
        ["-h" | "--help" | "help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown or missing subcommand\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let owned: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();

    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

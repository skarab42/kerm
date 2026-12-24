//! Cross-platform VHS visual docs and Remotion showcase recording runner.
//!
//! Run via `cargo xtask studio <subcommand>`:
//! - `validate` — validate all `.tape` files under `studio/tapes/` with `vhs validate`.
//! - `docs` — record feature documentation tapes (`studio/tapes/chat/[0-9]*.tape`).
//! - `showcase` — record Remotion showcase captures (`studio/tapes/showcase/*.tape`).
//! - `all` — record both `docs` and `showcase` tapes.

mod plan;
mod process;
mod runner;
#[cfg(test)]
mod tests;
mod vhs;

use crate::metadata::workspace_root;

pub(crate) const STUDIO_USAGE: &str = "\
Usage: cargo xtask studio <subcommand> [options]

Subcommands:
  validate               Validate all studio/tapes/**/*.tape files with `vhs validate`
  docs [options]         Record feature doc tapes (studio/tapes/chat/[0-9]*.tape)
  showcase [options]     Record Remotion showcase captures (studio/tapes/showcase/*.tape)
  all [options]          Record both docs and showcase tapes

Options (docs, showcase, all):
  --tape <name|path>     Record a single tape or split pair (`meet` / `meet-split`)
  --skip-build           Skip `cargo build` and reuse existing debug binaries
  --keep-config          Preserve isolated temporary config directories after recording";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordTarget {
    Docs,
    Showcase,
    All,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RecordOptions {
    pub(crate) tape: Option<String>,
    pub(crate) skip_build: bool,
    pub(crate) keep_config: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StudioCommand {
    Help,
    Validate,
    Record {
        target: RecordTarget,
        options: RecordOptions,
    },
}

fn parse_tape_value(value: &str) -> Result<String, String> {
    if value.is_empty() || value.starts_with("--") {
        return Err(format!("`--tape` requires a value\n\n{STUDIO_USAGE}"));
    }
    Ok(value.to_owned())
}

fn parse_record_options(args: &[&str]) -> Result<RecordOptions, String> {
    let mut options = RecordOptions::default();
    let mut index = 0;

    while index < args.len() {
        let arg = args[index];
        match arg {
            "--skip-build" => options.skip_build = true,
            "--keep-config" => options.keep_config = true,
            "--tape" => {
                index += 1;
                let value = args.get(index).copied().unwrap_or("");
                options.tape = Some(parse_tape_value(value)?);
            }
            _ if arg.starts_with("--tape=") => {
                let value = arg.trim_start_matches("--tape=");
                options.tape = Some(parse_tape_value(value)?);
            }
            _ => {
                return Err(format!("unknown studio option `{arg}`\n\n{STUDIO_USAGE}"));
            }
        }
        index += 1;
    }

    Ok(options)
}

fn has_help_flag(args: &[&str]) -> bool {
    args.iter().any(|&arg| matches!(arg, "-h" | "--help"))
}

pub(crate) fn parse_args(args: &[&str]) -> Result<StudioCommand, String> {
    match args {
        ["-h" | "--help" | "help"] => Ok(StudioCommand::Help),
        ["validate"] => Ok(StudioCommand::Validate),
        ["validate", rest @ ..] if has_help_flag(rest) => Ok(StudioCommand::Help),
        ["validate", rest @ ..] => Err(format!(
            "unexpected arguments for `studio validate`: {}\n\n{STUDIO_USAGE}",
            rest.join(" ")
        )),
        ["docs" | "showcase" | "all", rest @ ..] if has_help_flag(rest) => Ok(StudioCommand::Help),
        ["docs", rest @ ..] => Ok(StudioCommand::Record {
            target: RecordTarget::Docs,
            options: parse_record_options(rest)?,
        }),
        ["showcase", rest @ ..] => Ok(StudioCommand::Record {
            target: RecordTarget::Showcase,
            options: parse_record_options(rest)?,
        }),
        ["all", rest @ ..] => Ok(StudioCommand::Record {
            target: RecordTarget::All,
            options: parse_record_options(rest)?,
        }),
        [] => Err(format!("missing studio subcommand\n\n{STUDIO_USAGE}")),
        [other, ..] => Err(format!(
            "unknown studio subcommand `{other}`\n\n{STUDIO_USAGE}"
        )),
    }
}

pub(crate) fn run(args: &[&str]) -> Result<(), String> {
    let command = parse_args(args)?;
    let repo_root = workspace_root()?;

    match command {
        StudioCommand::Help => {
            println!("{STUDIO_USAGE}");
            Ok(())
        }
        StudioCommand::Validate => vhs::run_validate(&repo_root),
        StudioCommand::Record { target, options } => {
            runner::run_record(&repo_root, target, &options)
        }
    }
}

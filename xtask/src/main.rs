//! `cargo xtask`: the single entry point for the repository's automation.
//!
//! Automation is plain Rust over `std::process::Command` and `std::path`, so it behaves the
//! same on every OS and never assumes a shell or a Unix tool. Arguments are parsed by hand.
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool reports progress and failures on the terminal"
)]

mod arch;
mod check;
mod codegen;
mod fix;
mod python;
mod release;
mod soak;
mod wasm;
mod web;
mod workspace;

use std::process::ExitCode;

const HELP: &str = "Repository automation

Usage: cargo xtask <COMMAND>

Commands:
  fix              Auto-format code and refresh web/src/generated/synth_params.ts
  check [TARGET]   Run every check or a single target (all, arch, fmt, clippy, test, rust, deny, toml, docs, spell, codegen, wasm, linters, web)
  wasm             Build the WASM module and copy it into web/dist/
  release          Check, build the package, and tag the release of the version in Cargo.toml (v… and web-v…)
  soak             Run the Rust tests in rounds of 4096 new property cases each, until a test fails
  soak --rounds N  The same, stopping after N rounds that pass
  soak --from N    Start at round N (the high watermark a run prints, plus one); combines with --rounds
  codegen          Write the synth's tables as web/src/generated/synth_params.ts
  codegen --check  Fail if that file is stale (also part of `check`)

Options:
  -h, --help  Print help";

/// What the command line asks xtask to do.
#[derive(Debug, Eq, PartialEq)]
enum Request {
    /// Print the usage text.
    Help,
    /// Run `cargo xtask fix`.
    Fix,
    /// Run `cargo xtask check [target]`.
    Check { target: check::Target },
    /// Run `cargo xtask wasm`.
    Wasm,
    /// Run `cargo xtask codegen`, writing or only checking.
    Codegen { mode: codegen::Mode },
    /// Run `cargo xtask soak`.
    Soak(soak::Options),
    /// Run `cargo xtask release`.
    Release,
}

/// Interprets the arguments after the program name. No arguments prints the help.
fn parse(arguments: &[String]) -> Result<Request, String> {
    match arguments {
        [] => Ok(Request::Help),
        [command] if command == "-h" || command == "--help" => Ok(Request::Help),
        [command] if command == "fix" => Ok(Request::Fix),
        [command] if command == "check" => Ok(Request::Check {
            target: check::Target::All,
        }),
        [command, target] if command == "check" => Ok(Request::Check {
            target: check::Target::parse(target)?,
        }),
        [command] if command == "wasm" => Ok(Request::Wasm),
        [command] if command == "codegen" => Ok(Request::Codegen {
            mode: codegen::Mode::Write,
        }),
        [command, flag] if command == "codegen" && flag == "--check" => Ok(Request::Codegen {
            mode: codegen::Mode::Check,
        }),
        [command, rest @ ..] if command == "soak" => soak::Options::parse(rest).map(Request::Soak),
        [command] if command == "release" => Ok(Request::Release),
        [first, ..] => Err(format!("unknown command or argument `{first}`; try --help")),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let outcome = parse(&arguments).and_then(|request| match request {
        Request::Help => {
            println!("{HELP}");
            Ok(())
        }
        Request::Fix => fix::run(),
        Request::Check { target } => check::run(target),
        Request::Wasm => wasm::run(),
        Request::Codegen { mode } => codegen::run(mode),
        Request::Soak(options) => soak::run(&options),
        Request::Release => release::run(),
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(arguments: &[&str]) -> Result<Request, String> {
        let owned: Vec<String> = arguments.iter().map(|argument| (*argument).to_owned()).collect();
        parse(&owned)
    }

    #[test]
    fn no_arguments_and_help_flags_print_help() {
        assert_eq!(parse_strs(&[]), Ok(Request::Help));
        assert_eq!(parse_strs(&["--help"]), Ok(Request::Help));
        assert_eq!(parse_strs(&["-h"]), Ok(Request::Help));
    }

    #[test]
    fn every_command_is_recognized() {
        assert_eq!(parse_strs(&["fix"]), Ok(Request::Fix));
        assert_eq!(
            parse_strs(&["check"]),
            Ok(Request::Check {
                target: check::Target::All
            })
        );
        assert_eq!(
            parse_strs(&["check", "rust"]),
            Ok(Request::Check {
                target: check::Target::Rust
            })
        );
        assert_eq!(parse_strs(&["wasm"]), Ok(Request::Wasm));
        assert_eq!(parse_strs(&["release"]), Ok(Request::Release));
        assert_eq!(
            parse_strs(&["codegen"]),
            Ok(Request::Codegen {
                mode: codegen::Mode::Write
            })
        );
        assert_eq!(
            parse_strs(&["codegen", "--check"]),
            Ok(Request::Codegen {
                mode: codegen::Mode::Check
            })
        );
    }

    #[test]
    fn soak_passes_its_options_on() {
        assert_eq!(parse_strs(&["soak"]), Ok(Request::Soak(soak::Options::default())));
        assert_eq!(
            parse_strs(&["soak", "--from", "17"]),
            Ok(Request::Soak(soak::Options {
                rounds: None,
                from: core::num::NonZeroU64::new(17),
            }))
        );
        assert!(parse_strs(&["soak", "--rounds", "0"]).is_err());
    }

    #[test]
    fn unknown_commands_and_extra_arguments_are_errors() {
        assert!(parse_strs(&["serve"]).is_err());
        assert!(parse_strs(&["codegen", "--fast"]).is_err());
        assert!(parse_strs(&["check", "--fast"]).is_err());
        assert!(parse_strs(&["fix", "--all"]).is_err());
        assert!(parse_strs(&["release", "0.1.0"]).is_err());
    }
}

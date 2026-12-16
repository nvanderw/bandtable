//! Execution engine and CLI target parsing for `cargo xtask check`.

use std::io::Write;
use std::path::Path;

use super::steps::{STEPS, Step, TEST};
use crate::workspace;

/// Every target, in the order `cargo xtask check` runs them after the tool probe.
const ORDER: [Target; 12] = [
    Target::Arch,
    Target::Toml,
    Target::Docs,
    Target::Spell,
    Target::Fmt,
    Target::Clippy,
    Target::Test,
    Target::Deny,
    Target::Codegen,
    Target::Wasm,
    Target::Linters,
    Target::Web,
];

/// The `cargo` arguments of the `test` step, once its tool is known to be installed.
pub(crate) fn test_step_args(root: &Path) -> Result<&'static [&'static str], String> {
    ensure_step_tool(root, &TEST)?;
    Ok(TEST.args)
}

/// Which check target `cargo xtask check` should execute.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    /// Run every check.
    All,
    /// The known-failure ratchet.
    Arch,
    /// Rust formatting (`cargo fmt --all --check`).
    Fmt,
    /// Rust Clippy with `-D warnings` and unknown-lint escalation.
    Clippy,
    /// Rust workspace unit and integration tests.
    Test,
    /// All Rust checks (`fmt`, `clippy`, `test`).
    Rust,
    /// Supply-chain and license checks (`cargo deny check`).
    Deny,
    /// TOML formatting and schema lint (`tombi`).
    Toml,
    /// Markdown lint and formatting (`rumdl`).
    Docs,
    /// Repository-wide spelling (`cspell`).
    Spell,
    /// Generated TypeScript staleness check (`cargo xtask codegen --check`).
    Codegen,
    /// The WASM release build and its size budget (`cargo xtask wasm`).
    Wasm,
    /// The custom oxlint rules' type check and tests (`tools/linters/`).
    Linters,
    /// The package's type check, lint, format check and tests.
    Web,
}

impl Target {
    /// Every target with its command-line name.
    const NAMES: [(&'static str, Self); 14] = [
        ("all", Self::All),
        ("arch", Self::Arch),
        ("fmt", Self::Fmt),
        ("clippy", Self::Clippy),
        ("test", Self::Test),
        ("rust", Self::Rust),
        ("deny", Self::Deny),
        ("toml", Self::Toml),
        ("docs", Self::Docs),
        ("spell", Self::Spell),
        ("codegen", Self::Codegen),
        ("wasm", Self::Wasm),
        ("linters", Self::Linters),
        ("web", Self::Web),
    ];

    /// Parses a CLI target name for `cargo xtask check <target>`.
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        Self::NAMES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, target)| *target)
            .ok_or_else(|| {
                let names: Vec<&str> = Self::NAMES.iter().map(|(known, _)| *known).collect();
                format!("unknown check target `{name}`; expected one of: {}", names.join(", "))
            })
    }
}

/// Runs the requested check target. Fails fast on missing tools or failed checks.
pub(crate) fn run(target: Target) -> Result<(), String> {
    match target {
        Target::All => run_all(),
        Target::Arch => crate::arch::run(),
        Target::Fmt => run_named_steps(&["fmt"]),
        Target::Clippy => run_named_steps(&["clippy"]),
        Target::Test => run_named_steps(&["test"]),
        Target::Rust => run_named_steps(&["fmt", "clippy", "test"]),
        Target::Deny => run_named_steps(&["deny"]),
        Target::Toml => crate::python::check_toml(),
        Target::Docs => crate::python::check_docs(),
        Target::Spell => crate::web::check_spell(),
        Target::Codegen => crate::codegen::run(crate::codegen::Mode::Check),
        Target::Wasm => crate::wasm::run(),
        Target::Linters => crate::web::check_linters(),
        Target::Web => crate::web::run(),
    }
}

fn run_all() -> Result<(), String> {
    let root = workspace::root()?;
    ensure_tools_installed(&root, STEPS)?;
    for target in ORDER {
        run(target)?;
    }
    println!("xtask: all {} checks passed", ORDER.len());
    Ok(())
}

fn run_named_steps(names: &[&str]) -> Result<(), String> {
    let root = workspace::root()?;
    let selected: Vec<&Step> = STEPS.iter().filter(|step| names.contains(&step.name)).collect();
    for step in &selected {
        ensure_step_tool(&root, step)?;
    }
    for (position, step) in selected.iter().enumerate() {
        run_step(&root, position, selected.len(), step)?;
    }
    Ok(())
}

/// Reports every missing tool at once, so one install round suffices.
fn ensure_tools_installed(root: &Path, steps: &[Step]) -> Result<(), String> {
    let mut missing = Vec::new();
    for step in steps {
        if let Err(message) = ensure_step_tool(root, step) {
            missing.push(message);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("required tools are missing:\n{}", missing.join("\n")))
}

fn ensure_step_tool(root: &Path, step: &Step) -> Result<(), String> {
    let Some(requirement) = &step.requirement else {
        return Ok(());
    };
    if workspace::cargo_succeeds(root, requirement.probe)? {
        return Ok(());
    }
    Err(format!(
        "  `{}` needs {}. Install it with:\n      {}",
        step.name, requirement.tool, requirement.install
    ))
}

fn run_step(root: &Path, position: usize, total: usize, step: &Step) -> Result<(), String> {
    println!(
        "xtask: [{}/{}] {}: cargo {}",
        position.saturating_add(1),
        total,
        step.name,
        step.args.join(" ")
    );
    let mut command = workspace::cargo(root);
    command.args(step.args);
    let start_error = |error: std::io::Error| format!("failed to start `cargo {}`: {error}", step.args.join(" "));
    if step.forbidden_output.is_none() {
        let status = command.status().map_err(start_error)?;
        return verdict(step, status.success(), "");
    }
    // Output is captured so it can be searched, then replayed unchanged.
    let output = command.output().map_err(start_error)?;
    let replay_error = |error: std::io::Error| format!("failed to replay output: {error}");
    std::io::stdout().write_all(&output.stdout).map_err(replay_error)?;
    std::io::stderr().write_all(&output.stderr).map_err(replay_error)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    verdict(step, output.status.success(), &stderr)
}

/// Decides whether a finished step passed: it must exit successfully and must not have printed
/// the step's forbidden output.
fn verdict(step: &Step, exited_successfully: bool, stderr: &str) -> Result<(), String> {
    if !exited_successfully {
        return Err(format!("`{}` failed", step.name));
    }
    match &step.forbidden_output {
        Some(forbidden) if stderr.contains(forbidden.marker) => Err(format!("`{}` failed: {}", step.name, forbidden.reason)),
        Some(_) | None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step_named(name: &str) -> &'static Step {
        STEPS.iter().find(|step| step.name == name).unwrap()
    }

    #[test]
    fn every_name_parses_to_its_target_and_others_fail() {
        for (name, target) in Target::NAMES {
            assert_eq!(Target::parse(name), Ok(target));
        }
        assert!(Target::parse("unknown").unwrap_err().contains("all, arch"));
    }

    #[test]
    fn check_all_runs_every_target_once_and_the_wasm_build_before_the_package_tests() {
        for (_, target) in Target::NAMES {
            let runs = ORDER.iter().filter(|other| **other == target).count();
            let expected = usize::from(!matches!(target, Target::All | Target::Rust));
            assert_eq!(runs, expected, "{target:?}");
        }
        let position = |target| ORDER.iter().position(|other| *other == target);
        assert!(position(Target::Wasm) < position(Target::Web));
    }

    #[test]
    fn a_failing_exit_status_fails_the_step() {
        assert!(verdict(step_named("test"), false, "").is_err());
    }

    #[test]
    fn clippy_fails_on_an_unknown_lint_warning_even_when_it_exits_successfully() {
        let stderr = "note: `#[warn(unknown_lints)]` on by default";
        let error = verdict(step_named("clippy"), true, stderr).unwrap_err();
        assert!(error.contains("unknown to this toolchain"));
    }

    #[test]
    fn clean_output_passes() {
        assert!(verdict(step_named("clippy"), true, "Finished").is_ok());
        assert!(verdict(step_named("fmt"), true, "").is_ok());
    }
}

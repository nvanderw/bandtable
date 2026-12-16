//! The Python-hosted checks and formatters: `tombi` for TOML and `rumdl` for Markdown.
//!
//! Tools are resolved from `.venv/Scripts` (Windows) or `.venv/bin` (Unix) first, falling back
//! to `PATH`, so a local `.venv` works without activation.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::workspace;

const INSTALL_HINT: &str = "install the tools with `python -m venv .venv` and `pip install -r requirements-dev.txt`";

/// Checks TOML formatting and schema validity via `tombi`.
pub(crate) fn check_toml() -> Result<(), String> {
    let root = workspace::root()?;
    run_tool(&root, "tombi", &["format", "--check"])?;
    run_tool(&root, "tombi", &["lint"])
}

/// Formats all repository TOML files via `tombi`.
pub(crate) fn format_toml(root: &Path) -> Result<(), String> {
    run_tool(root, "tombi", &["format"])
}

/// Checks Markdown lint and line-length rules via `rumdl`.
pub(crate) fn check_docs() -> Result<(), String> {
    let root = workspace::root()?;
    run_tool(&root, "rumdl", &["check", "."])
}

/// Formats repository Markdown files via `rumdl fmt`.
pub(crate) fn format_docs(root: &Path) -> Result<(), String> {
    run_tool(root, "rumdl", &["fmt", "."])
}

fn run_tool(root: &Path, tool: &str, args: &[&str]) -> Result<(), String> {
    let program = find_tool(root, tool)?;
    println!("xtask: {tool}: {} {}", program.display(), args.join(" "));
    let status = Command::new(&program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|error| format!("failed to start `{tool}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{tool} {}` failed", args.join(" ")))
    }
}

fn find_tool(root: &Path, tool: &str) -> Result<PathBuf, String> {
    if let Some(path) = venv_candidate(root, tool) {
        return Ok(path);
    }
    let on_path = Command::new(tool)
        .current_dir(root)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if on_path {
        return Ok(PathBuf::from(tool));
    }
    Err(format!("`{tool}` is not installed; {INSTALL_HINT}"))
}

fn venv_candidate(root: &Path, tool: &str) -> Option<PathBuf> {
    let candidates = if cfg!(windows) {
        [
            PathBuf::from(".venv").join("Scripts").join(format!("{tool}.exe")),
            PathBuf::from(".venv").join("Scripts").join(tool),
        ]
    } else {
        [
            PathBuf::from(".venv").join("bin").join(tool),
            PathBuf::from(".venv").join("bin").join(format!("{tool}.exe")),
        ]
    };
    candidates.into_iter().map(|rel| root.join(rel)).find(|path| path.is_file())
}

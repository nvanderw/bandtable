//! The Node checks and formatters: the package's scripts in `web/`, the custom oxlint rules in
//! `tools/linters/`, `cspell` and `oxfmt`.
//!
//! Every tool is invoked through Node, npm or npx with explicit arguments built in Rust, so the
//! behavior is the same on Windows, Linux and macOS.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::workspace;

/// The npm scripts to run inside `web/`, in order, cheapest first.
const SCRIPTS: [&str; 4] = ["typecheck", "lint", "format:check", "test"];

/// `npm` and `npx` are `.cmd` batch wrappers on Windows.
const fn npm_program() -> &'static str {
    if cfg!(windows) { "npm.cmd" } else { "npm" }
}

const fn npx_program() -> &'static str {
    if cfg!(windows) { "npx.cmd" } else { "npx" }
}

fn npm(dir: &Path) -> Command {
    let mut command = Command::new(npm_program());
    command.current_dir(dir);
    command
}

fn npx(root: &Path) -> Command {
    let mut command = Command::new(npx_program());
    command.current_dir(root);
    command
}

/// Formats JSON, TypeScript and YAML files via `oxfmt`.
pub(crate) fn format(root: &Path) -> Result<(), String> {
    ensure_installed(root)?;
    run_npx(root, "oxfmt", &["oxfmt", "--write", "."])
}

/// Type-checks the custom oxlint rules in `tools/linters/`, runs their tests, lints them, and checks
/// the formatting of the whole repository.
pub(crate) fn check_linters() -> Result<(), String> {
    let root = workspace::root()?;
    ensure_installed(&root)?;
    run_npx(
        &root,
        "tsc (tools/linters)",
        &["tsc", "-p", "tools/linters/tsconfig.json", "--noEmit"],
    )?;
    run_node_tests(&root, &root.join("tools").join("linters"))?;
    run_npx(
        &root,
        "oxlint (tools/linters)",
        &["oxlint", "--config", ".oxlintrc.json", "tools/linters"],
    )?;
    run_npx(&root, "oxfmt", &["oxfmt", "--config", ".oxfmtrc.json", "--check", "."])
}

/// Runs repository-wide spelling checks via `cspell`.
pub(crate) fn check_spell() -> Result<(), String> {
    let root = workspace::root()?;
    ensure_installed(&root)?;
    run_npx(&root, "cspell", &["cspell", "--no-progress", "**"])
}

/// Runs the package's scripts (`typecheck`, `lint`, `format:check`, `test`).
pub(crate) fn run() -> Result<(), String> {
    let root = workspace::root()?;
    let web = root.join("web");
    ensure_installed(&root)?;
    for script in SCRIPTS {
        println!("xtask: web: npm run {script}");
        let status = npm(&web)
            .args(["run", script])
            .status()
            .map_err(|error| format!("failed to start npm: {error}"))?;
        if !status.success() {
            return Err(format!("`web` failed: `npm run {script}` did not succeed"));
        }
    }
    Ok(())
}

/// Fails with the exact install command if Node, npm or the root `node_modules` are missing.
fn ensure_installed(root: &Path) -> Result<(), String> {
    let npm_works = npm(root)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !npm_works {
        return Err("`web` needs Node.js 22.18+ with npm. Install it from https://nodejs.org and \
             make sure `npm` is on the PATH"
            .to_owned());
    }
    if !root.join("node_modules").is_dir() {
        return Err("`web` needs its packages. Install them with:\n      npm ci".to_owned());
    }
    Ok(())
}

fn run_node_tests(root: &Path, linters_dir: &Path) -> Result<(), String> {
    let tests: Vec<String> = collect_tests(linters_dir)?
        .iter()
        .map(|path| path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/"))
        .collect();
    if tests.is_empty() {
        return Err("`linters` failed: no *.test.ts files found under tools/linters/".to_owned());
    }
    println!("xtask: linters: node --test ({} test files)", tests.len());
    let status = Command::new("node")
        .current_dir(root)
        .arg("--test")
        .args(&tests)
        .status()
        .map_err(|error| format!("failed to start `node`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("`linters` failed: custom linter unit tests did not succeed".to_owned())
    }
}

fn run_npx(root: &Path, label: &str, args: &[&str]) -> Result<(), String> {
    println!("xtask: {label}: npx {}", args.join(" "));
    let status = npx(root)
        .args(args)
        .status()
        .map_err(|error| format!("failed to start npx: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{label}` failed"))
    }
}

/// Every `*.test.ts` under `dir`, sorted.
fn collect_tests(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    walk_tests(dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk_tests(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))? {
        let path = entry.map_err(|error| format!("cannot read entry: {error}"))?.path();
        if path.is_dir() {
            walk_tests(&path, out)?;
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".test.ts"))
        {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_exist_in_package_json() {
        let root = workspace::root().unwrap();
        let package = std::fs::read_to_string(root.join("web").join("package.json")).unwrap();
        for script in SCRIPTS {
            assert!(
                package.contains(&format!("\"{script}\":")),
                "web/package.json has no `{script}` script"
            );
        }
    }

    #[test]
    fn the_linter_tests_are_found() {
        let root = workspace::root().unwrap();
        assert_eq!(collect_tests(&root.join("tools").join("linters")).unwrap().len(), 4);
    }
}

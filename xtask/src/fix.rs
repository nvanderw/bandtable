//! `cargo xtask fix`: auto-formats source files and refreshes the generated tables.

use crate::{codegen, python, web, workspace};

/// Runs the formatters and the generator in place.
pub(crate) fn run() -> Result<(), String> {
    let root = workspace::root()?;
    python::format_toml(&root)?;
    python::format_docs(&root)?;
    println!("xtask: fix: cargo fmt --all");
    let status = workspace::cargo(&root)
        .args(["fmt", "--all"])
        .status()
        .map_err(|error| format!("failed to start `cargo fmt --all`: {error}"))?;
    if !status.success() {
        return Err("`fix` failed: `cargo fmt --all` did not succeed".to_owned());
    }
    codegen::run(codegen::Mode::Write)?;
    web::format(&root)?;
    println!("xtask: fix complete");
    Ok(())
}

//! Locating the repository root and spawning `cargo` from it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The repository root: the parent of this crate's directory.
///
/// Resolved at compile time from `CARGO_MANIFEST_DIR`, so it does not depend on the directory
/// `cargo xtask` is invoked from.
pub(crate) fn root() -> Result<PathBuf, String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} has no parent directory", manifest_dir.display()))
}

/// A `cargo` command that runs in the repository root.
///
/// Uses the `CARGO` variable that cargo sets for its children, so xtask runs the same
/// toolchain that launched it.
pub(crate) fn cargo(root: &Path) -> Command {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(program);
    command.current_dir(root);
    command
}

/// Cargo's target directory: `CARGO_TARGET_DIR` if set (resolved relative to `root`), else
/// `<root>/target/`.
pub(crate) fn target_directory(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |dir| root.join(dir))
}

/// Whether `cargo <args>` exits successfully, with its output discarded.
///
/// Used to probe for optional tools such as `cargo deny`.
pub(crate) fn cargo_succeeds(root: &Path, args: &[&str]) -> Result<bool, String> {
    let status = cargo(root)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("failed to start cargo: {error}"))?;
    Ok(status.success())
}

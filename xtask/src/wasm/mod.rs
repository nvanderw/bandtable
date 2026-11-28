//! `cargo xtask wasm`: builds the synth's WASM module and copies it into `web/public/`.
//!
//! Plain `std::process` and `std::fs`, no npm script and no `cp` (docs/cross-platform.md). The
//! size budget is enforced here so that a dependency or a `format!` that bloats the module fails
//! the build.

use std::path::{Path, PathBuf};

use crate::workspace;

/// The size budget of the module (plans/phase-0.md, 0.10). Tables are generated at startup, not
/// embedded, so the module is code only.
const BUDGET_BYTES: u64 = 200 * 1024;

/// The target that has no operating system, which is what an `AudioWorklet` can instantiate.
const TARGET: &str = "wasm32-unknown-unknown";

/// The file name `cargo` gives the `cdylib` of `mt-synth-wasm`.
const BUILT_NAME: &str = "mt_synth_wasm.wasm";

/// The file name the web shell loads.
pub(crate) const PUBLISHED_NAME: &str = "mt_synth.wasm";

/// Builds the module, checks its size and copies it to `web/public/`.
pub(crate) fn run() -> Result<(), String> {
    let root = workspace::root()?;
    println!("xtask: wasm: cargo build -p mt-synth-wasm --release --target {TARGET}");
    let status = workspace::cargo(&root)
        .args([
            "build",
            "-p",
            "mt-synth-wasm",
            "--release",
            "--target",
            TARGET,
        ])
        .status()
        .map_err(|error| format!("failed to start cargo: {error}"))?;
    if !status.success() {
        return Err("`wasm` failed: the WASM build did not succeed".to_owned());
    }
    let built = target_directory(&root)
        .join(TARGET)
        .join("release")
        .join(BUILT_NAME);
    let bytes = std::fs::read(&built)
        .map_err(|error| format!("cannot read {}: {error}", built.display()))?;
    check_size(u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
    let published = root.join("web").join("public").join(PUBLISHED_NAME);
    publish(&published, &bytes)?;
    println!(
        "xtask: wasm: {} bytes (budget {BUDGET_BYTES}) -> {}",
        bytes.len(),
        published.display()
    );
    Ok(())
}

/// Where cargo puts build output: `CARGO_TARGET_DIR` if set, else `target/` in the repository.
fn target_directory(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

/// Fails if the module is over budget.
fn check_size(size_bytes: u64) -> Result<(), String> {
    if size_bytes > BUDGET_BYTES {
        return Err(format!(
            "`wasm` failed: the module is {size_bytes} bytes, over the budget of {BUDGET_BYTES}"
        ));
    }
    Ok(())
}

/// Writes the module, creating `web/public/` if it does not exist yet.
fn publish(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(directory) = destination.parent() {
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    }
    std::fs::write(destination, bytes)
        .map_err(|error| format!("cannot write {}: {error}", destination.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_at_the_budget_passes_and_one_byte_over_fails() {
        assert!(check_size(BUDGET_BYTES).is_ok());
        assert!(check_size(BUDGET_BYTES + 1).is_err());
    }

    #[test]
    fn publish_creates_missing_directories() {
        let directory =
            std::env::temp_dir().join(format!("xtask-wasm-test-{}", std::process::id()));
        let destination = directory.join("public").join(PUBLISHED_NAME);
        publish(&destination, b"\0asm").unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"\0asm");
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

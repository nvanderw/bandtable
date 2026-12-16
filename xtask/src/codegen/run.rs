//! Generating and checking the TypeScript file under `web/src/generated/`.

use std::path::{Path, PathBuf};

use super::synth_params;
use crate::workspace;

/// The generated file, relative to `web/src/generated/`.
const OUTPUT: &str = "synth_params.ts";

/// Whether to write the file or only compare it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    /// Write the file, creating its directory.
    Write,
    /// Fail if the file is missing or differs.
    Check,
}

/// Runs codegen in `mode` for the repository.
pub(crate) fn run(mode: Mode) -> Result<(), String> {
    let root = workspace::root()?;
    let path = output_path(&root);
    let text = synth_params::typescript();
    match mode {
        Mode::Write => {
            let changed = write(&path, &text)?;
            let verb = if changed { "wrote" } else { "unchanged:" };
            println!("xtask: codegen: {verb} {}", path.display());
            Ok(())
        }
        Mode::Check => {
            println!("xtask: codegen: checking {} is up to date", path.display());
            verify(&path, &text)
        }
    }
}

fn output_path(root: &Path) -> PathBuf {
    ["web", "src", "generated", OUTPUT]
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

/// Writes `text` unless the file already holds exactly it. Returns whether it wrote. The text is
/// `\n`-only, which is checked here rather than trusted.
fn write(path: &Path, text: &str) -> Result<bool, String> {
    if text.contains('\r') {
        return Err("`codegen` failed: the generated text contains a carriage return".to_owned());
    }
    if std::fs::read(path).is_ok_and(|existing| existing == text.as_bytes()) {
        return Ok(false);
    }
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    }
    std::fs::write(path, text).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(true)
}

/// Fails unless the file holds exactly `text`.
fn verify(path: &Path, text: &str) -> Result<(), String> {
    let existing = std::fs::read(path).map_err(|error| {
        format!(
            "`codegen` failed: cannot read {} ({error}); run `cargo xtask codegen`",
            path.display()
        )
    })?;
    if existing == text.as_bytes() {
        return Ok(());
    }
    Err(format!(
        "`codegen` failed: {} is stale; run `cargo xtask codegen` and commit the result",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("xtask-codegen-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&directory).ok();
        directory
    }

    #[test]
    fn writing_twice_is_idempotent_and_the_check_agrees() {
        let directory = scratch("idempotent");
        let path = directory.join("generated").join(OUTPUT);
        assert_eq!(write(&path, "export type A = number;\n"), Ok(true));
        assert_eq!(write(&path, "export type A = number;\n"), Ok(false));
        assert_eq!(verify(&path, "export type A = number;\n"), Ok(()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_stale_or_missing_file_fails_the_check() {
        let directory = scratch("stale");
        let path = directory.join(OUTPUT);
        assert!(verify(&path, "x").unwrap_err().contains("cargo xtask codegen"));
        write(&path, "old\n").unwrap();
        assert!(verify(&path, "new\n").unwrap_err().contains("stale"));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_carriage_return_is_refused() {
        let directory = scratch("crlf");
        assert!(write(&directory.join(OUTPUT), "a\r\nb\n").is_err());
    }

    #[test]
    fn the_file_on_disk_is_current() {
        // The same check that `cargo xtask check` runs, so a stale file also fails `cargo test`.
        assert_eq!(run(Mode::Check), Ok(()));
    }
}

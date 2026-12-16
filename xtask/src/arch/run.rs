//! Entrypoint for `cargo xtask check arch`.

use crate::workspace;

use super::known_failures;

/// Runs the checks of the tree's shape.
pub(crate) fn run() -> Result<(), String> {
    let root = workspace::root()?;
    let violations = known_failures::check_known_failures(&root)?;
    if violations.is_empty() {
        println!("xtask: arch: known failures ok");
        return Ok(());
    }
    Err(format!(
        "`arch` failed with {} violation(s):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_passes() {
        assert_eq!(run(), Ok(()));
    }
}

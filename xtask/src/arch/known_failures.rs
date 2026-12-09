//! The ratchet on known failures of properties (docs/testing.md, "Known failures").
//!
//! A line of `crates/*/tests/known_failures/<property>.txt` is a case that fails today. The
//! property harness makes sure it still fails. This check makes sure that each one is owned by a
//! step of a plan, and that their number only goes down unless a commit raises it on purpose.

use std::path::{Path, PathBuf};

/// The number of known failures in the tree. A commit that fixes one lowers it; a plan step that
/// records a new one raises it, and names that step on the new line.
const KNOWN_FAILURES: usize = 1;

/// Checks every known failure's form and owner, and their number.
pub(super) fn check_known_failures(root: &Path) -> Result<Vec<String>, String> {
    let mut violations = Vec::new();
    let mut count = 0_usize;
    for path in known_failure_files(root)? {
        let text = std::fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        for (index, (case, owner)) in text
            .lines()
            .enumerate()
            .filter_map(|(index, line)| Some((index, case_and_owner(line)?)))
        {
            count = count.saturating_add(1);
            if let Some(problem) = problem_of(root, case, owner) {
                violations.push(format!("{}:{}: {problem}", path.display(), index.saturating_add(1)));
            }
        }
    }
    violations.extend(count_violation(count, KNOWN_FAILURES));
    Ok(violations)
}

/// Every `crates/<crate>/tests/known_failures/*.txt`, in a fixed order.
fn known_failure_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let crates = root.join("crates");
    let listing = std::fs::read_dir(&crates).map_err(|error| format!("cannot list {}: {error}", crates.display()))?;
    let mut files = Vec::new();
    for entry in listing.flatten() {
        let Ok(known) = std::fs::read_dir(entry.path().join("tests").join("known_failures")) else {
            continue;
        };
        files.extend(
            known
                .flatten()
                .map(|file| file.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "txt")),
        );
    }
    files.sort();
    Ok(files)
}

/// The case of a line and the text after its `#`; `None` for a comment line or a blank one.
fn case_and_owner(line: &str) -> Option<(&str, &str)> {
    let (case, owner) = line.split_once('#').unwrap_or((line, ""));
    let case = case.trim();
    (!case.is_empty()).then(|| (case, owner.trim()))
}

/// What is wrong with a line, if anything.
///
/// The harness skips a line that is not draws without a word, so such a line would count here as a
/// known failure that nothing replays.
fn problem_of(root: &Path, case: &str, owner: &str) -> Option<&'static str> {
    let is_draws = case == "-" || case.split_whitespace().all(|word| word.parse::<u64>().is_ok());
    if !is_draws {
        return Some("not a sequence of draws (decimal numbers separated by spaces): the tests would skip this line");
    }
    if !names_a_plan_step(root, owner) {
        return Some("a known failure names its plan and step after `#`, as in `# plans/archive/synth-polish.md P.7: ...`");
    }
    None
}

/// Whether `owner` starts with a plan file that exists and a step of it.
fn names_a_plan_step(root: &Path, owner: &str) -> bool {
    let mut words = owner.split_whitespace();
    let plan_exists = words
        .next()
        .is_some_and(|plan| plan.starts_with("plans/") && root.join(plan).is_file());
    plan_exists && words.next().is_some()
}

/// What is wrong with `count` known failures where `expected` are committed, if anything.
fn count_violation(count: usize, expected: usize) -> Option<String> {
    let advice = match count.cmp(&expected) {
        core::cmp::Ordering::Equal => return None,
        core::cmp::Ordering::Greater => "fix the new one, or raise the number in the commit of the plan step that records it",
        core::cmp::Ordering::Less => "one was fixed, so lower the number to keep it from coming back",
    };
    Some(format!(
        "{count} known failures in crates/*/tests/known_failures/, but KNOWN_FAILURES in xtask/src/arch/known_failures.rs is \
         {expected}: {advice}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;

    #[test]
    fn a_line_with_a_case_has_an_owner_and_other_lines_have_none() {
        assert_eq!(
            case_and_owner("1 1000 # plans/archive/synth-polish.md P.7: a gain"),
            Some(("1 1000", "plans/archive/synth-polish.md P.7: a gain"))
        );
        assert_eq!(case_and_owner("1 1000"), Some(("1 1000", "")));
        assert_eq!(case_and_owner("# a comment"), None);
        assert_eq!(case_and_owner("   "), None);
    }

    #[test]
    fn a_line_is_draws_owned_by_a_plan_that_exists_and_a_step() {
        // The index of the plans is never archived, so it stands for a plan here.
        let root = workspace::root().unwrap();
        let problem = |case, owner| problem_of(&root, case, owner);
        assert_eq!(problem("1 1000", "plans/README.md X.1: a gain"), None);
        assert_eq!(problem("-", "plans/README.md X.1"), None);
        assert!(
            problem("[1, 1000]", "plans/README.md X.1")
                .unwrap()
                .contains("not a sequence of draws")
        );
        for owner in ["plans/README.md", "plans/no-such-plan.md X.1", "X.1 of the plans", ""] {
            assert!(
                problem("1 1000", owner).unwrap().contains("names its plan and step"),
                "{owner}"
            );
        }
    }

    #[test]
    fn the_number_is_held_in_both_directions() {
        assert_eq!(count_violation(4, 4), None);
        assert_eq!(count_violation(0, 0), None);
        assert!(count_violation(5, 4).unwrap().contains("raise the number"));
        assert!(count_violation(3, 4).unwrap().contains("lower the number"));
    }
}

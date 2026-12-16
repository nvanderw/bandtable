//! Regression files: shrunk failing choice sequences, committed and replayed forever.
//!
//! Format: one sequence per line, decimal draws separated by spaces, then `#` and the `Debug` form
//! of the case the sequence gave when the line was last written; a line that starts with `#` is a
//! comment; the empty sequence is written as `-`. Line endings are `\n`, and `\r\n` is accepted on
//! read.
//!
//! A sequence means what today's generator makes of it. The `Debug` form beside it is how a reader
//! sees the case, and how a change of the generator is noticed: a replay that gives another form
//! rewrites the line, and the file then shows as changed in `git status`.
//!
//! The files of known failures have the same form. Before its random cases, a property replays its
//! regression lines, which must pass, and then its known failures, which must fail.

use core::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::runner::{Evaluation, Failure, Property, evaluate};
use crate::source::Source;

/// One sequence of a regression file.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Line {
    /// The draws to replay.
    pub(crate) choices: Vec<u64>,
    /// The `Debug` form recorded beside them, if any.
    pub(crate) case: Option<String>,
}

/// Reads every sequence in the file. A missing file is no sequences. Malformed lines are skipped.
pub(crate) fn read(path: &Path) -> Vec<Line> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines().filter_map(parse_line).collect()
}

/// Parses one line; `None` for comments, blank lines and malformed lines.
fn parse_line(line: &str) -> Option<Line> {
    let (content, comment) = line.split_once('#').unwrap_or((line, ""));
    let content = content.trim();
    if content.is_empty() {
        return None;
    }
    let choices = if content == "-" {
        Vec::new()
    } else {
        content
            .split_whitespace()
            .map(|word| word.parse::<u64>().ok())
            .collect::<Option<Vec<u64>>>()?
    };
    let comment = comment.trim();
    Some(Line {
        choices,
        case: (!comment.is_empty()).then(|| comment.to_owned()),
    })
}

/// A `Debug` form on one line, with single spaces: the form in which it is written and compared.
pub(crate) fn one_line(case: &str) -> String {
    let words: Vec<&str> = case.split_whitespace().collect();
    words.join(" ")
}

/// Formats one sequence and its case as a file line, without the newline.
fn format_line(sequence: &[u64], case: &str) -> String {
    let draws = if sequence.is_empty() {
        "-".to_owned()
    } else {
        let words: Vec<String> = sequence.iter().map(u64::to_string).collect();
        words.join(" ")
    };
    format!("{draws} # {}", one_line(case))
}

/// Appends `sequence` to the file unless it is already there, creating the file and directory.
pub(crate) fn record(path: &Path, name: &str, sequence: &[u64], case: &str) -> io::Result<()> {
    if read(path).iter().any(|known| known.choices == sequence) {
        return Ok(());
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut text = fs::read_to_string(path).unwrap_or_else(|_| {
        format!(
            "# Shrunk failing cases for `{name}`. Committed on purpose: each line is replayed\n\
             # before any random case. See bandtable-proptest.\n"
        )
    });
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format_line(sequence, case));
    text.push('\n');
    fs::write(path, text)
}

/// Rewrites the file with `cases` beside its sequences, in order. Every other line is kept.
pub(crate) fn annotate(path: &Path, cases: &[String]) -> io::Result<()> {
    let text = fs::read_to_string(path)?;
    let mut cases = cases.iter();
    let mut rewritten = String::with_capacity(text.len());
    for line in text.lines() {
        // A case is taken only for a line that holds a sequence.
        match parse_line(line).and_then(|parsed| Some((parsed, cases.next()?))) {
            Some((parsed, case)) => rewritten.push_str(&format_line(&parsed.choices, case)),
            None => rewritten.push_str(line),
        }
        rewritten.push('\n');
    }
    fs::write(path, rewritten)
}

/// Replays every line of the regression file at `path`, and fails on the first that fails.
///
/// A line's draws mean what today's generator makes of them. If the cases they give are no longer
/// the ones written beside them (the generator changed, or a type's `Debug` form did), the file is
/// rewritten with today's, so that the change shows in `git status` and is looked at.
fn replay_regressions<T: fmt::Debug, R: Property>(
    path: &Path,
    name: &str,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Result<(), Failure> {
    let lines = read(path);
    let mut cases = Vec::with_capacity(lines.len());
    for (number, line) in lines.iter().enumerate() {
        let evaluation = evaluate(Source::replay(line.choices.clone()), generate, property);
        if let Some(message) = evaluation.failure {
            return Err(Failure {
                name: name.to_owned(),
                counterexample: evaluation.counterexample,
                message,
                choices: evaluation.recording.trace,
                origin: format!("regression case {}", number.saturating_add(1)),
            });
        }
        cases.push(one_line(&evaluation.counterexample));
    }
    if lines.iter().zip(&cases).any(|(line, case)| line.case.as_ref() != Some(case)) {
        // A file that cannot be written (a read-only checkout) must not fail a passing property.
        let _annotated = annotate(path, &cases);
    }
    Ok(())
}

/// Replays every line of the known failures at `path`, and returns the draws of each line as the
/// generator replayed them.
///
/// A known failure is a case that fails today and waits for its fix in a step of a plan
/// (docs/testing.md). Each line must still fail: when one passes, its bug is fixed, and the test
/// fails until the line is moved to the regression file, where it is replayed forever.
fn replay_known_failures<T: fmt::Debug, R: Property>(
    path: &Path,
    name: &str,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Result<Vec<Vec<u64>>, Failure> {
    let lines = read(path);
    let mut known = Vec::with_capacity(lines.len());
    for (number, line) in lines.iter().enumerate() {
        let evaluation = evaluate(Source::replay(line.choices.clone()), generate, property);
        if evaluation.failure.is_none() {
            return Err(Failure {
                name: name.to_owned(),
                counterexample: evaluation.counterexample,
                message: format!(
                    "this known failure passes now. If the counterexample below is the case its line describes, the bug is \
                     fixed: move the line from {} to tests/regressions/{name}.txt and lower KNOWN_FAILURES \
                     (docs/testing.md). If it is another case, the generator changed, and the failing case must be found again",
                    path.display()
                ),
                choices: evaluation.recording.trace,
                origin: format!("known failure {}", number.saturating_add(1)),
            });
        }
        known.push(evaluation.recording.trace);
    }
    Ok(known)
}

/// The regression file of a property, if the [`Config`] has a directory for them.
fn regression_path(config: &Config, name: &str) -> Option<PathBuf> {
    config
        .regression_dir
        .as_ref()
        .map(|directory| directory.join(format!("{name}.txt")))
}

/// Replays a property's regression lines, then its known failures, and returns the draws of its
/// known failures.
///
/// # Errors
///
/// The first regression line that fails, or the first known failure that passes.
pub(crate) fn replay_files<T: fmt::Debug, R: Property>(
    config: &Config,
    name: &str,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Result<Vec<Vec<u64>>, Failure> {
    if let Some(path) = regression_path(config, name) {
        replay_regressions(&path, name, generate, property)?;
    }
    config.known_failure_dir.as_ref().map_or(Ok(Vec::new()), |directory| {
        replay_known_failures(&directory.join(format!("{name}.txt")), name, generate, property)
    })
}

/// The failure of `evaluation`, written to the property's regression file so that every later run
/// replays it first.
pub(crate) fn recorded_failure(config: &Config, name: &str, origin: String, evaluation: Evaluation) -> Failure {
    if let Some(path) = regression_path(config, name) {
        // A write failure must not hide the property failure it was recording.
        let _recorded = record(&path, name, &evaluation.recording.trace, &evaluation.counterexample);
    }
    Failure {
        name: name.to_owned(),
        counterexample: evaluation.counterexample,
        message: evaluation.failure.unwrap_or_default(),
        choices: evaluation.recording.trace,
        origin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(choices: &[u64], case: Option<&str>) -> Line {
        Line {
            choices: choices.to_vec(),
            case: case.map(str::to_owned),
        }
    }

    #[test]
    fn lines_round_trip() {
        for sequence in [vec![], vec![0], vec![1, 2, u64::MAX]] {
            let written = format_line(&sequence, "Case { a: 1 }");
            assert_eq!(parse_line(&written), Some(line(&sequence, Some("Case { a: 1 }"))));
        }
    }

    #[test]
    fn comments_blanks_and_garbage_are_skipped() {
        assert_eq!(parse_line("# note"), None);
        assert_eq!(parse_line("   "), None);
        assert_eq!(parse_line("1 two 3"), None);
        assert_eq!(parse_line("4 5"), Some(line(&[4, 5], None)));
        assert_eq!(parse_line("4 5 #"), Some(line(&[4, 5], None)));
        assert_eq!(parse_line("4 5 # a # b"), Some(line(&[4, 5], Some("a # b"))));
    }

    #[test]
    fn a_case_of_several_lines_is_written_on_one() {
        assert_eq!(format_line(&[7], "Case {\n    a: 1,\n}"), "7 # Case { a: 1, }");
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bandtable-proptest-{name}-{}", std::process::id()))
    }

    #[test]
    fn recording_creates_the_file_and_deduplicates() {
        let directory = scratch("record");
        let path = directory.join("nested").join("case.txt");
        record(&path, "case", &[1, 2], "(1, 2)").unwrap();
        record(&path, "case", &[1, 2], "(1, 2)").unwrap();
        record(&path, "case", &[], "()").unwrap();
        let sequences: Vec<Vec<u64>> = read(&path).into_iter().map(|known| known.choices).collect();
        assert_eq!(sequences, vec![vec![1, 2], vec![]]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains('\r'));
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn annotating_rewrites_the_cases_and_keeps_every_other_line() {
        let directory = scratch("annotate");
        let path = directory.join("case.txt");
        fs::create_dir_all(&directory).unwrap();
        fs::write(&path, "# header\n1 2\n\nnot a line\n- # old\n").unwrap();
        annotate(&path, &["(1, 2)".to_owned(), "()".to_owned()]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# header\n1 2 # (1, 2)\n\nnot a line\n- # ()\n"
        );
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_missing_file_has_no_sequences() {
        assert_eq!(read(Path::new("definitely/not/here.txt")), Vec::new());
    }
}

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

use std::fs;
use std::io;
use std::path::Path;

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
             # before any random case. See mt-proptest.\n"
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

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mt-proptest-{name}-{}", std::process::id()))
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

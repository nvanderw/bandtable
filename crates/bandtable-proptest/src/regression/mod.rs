//! Regression files: shrunk failing choice sequences, committed and replayed forever.
//!
//! Format: one sequence per line, decimal draws separated by spaces; `#` starts a comment; the
//! empty sequence is written as `-`. Line endings are `\n`, and `\r\n` is accepted on read.

use std::fs;
use std::io;
use std::path::Path;

/// Reads every sequence in the file. A missing file is no sequences. Malformed lines are skipped.
pub(crate) fn read(path: &Path) -> Vec<Vec<u64>> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines().filter_map(parse_line).collect()
}

/// Parses one line; `None` for comments, blank lines and malformed lines.
fn parse_line(line: &str) -> Option<Vec<u64>> {
    let content = line.split('#').next().unwrap_or("").trim();
    if content.is_empty() {
        return None;
    }
    if content == "-" {
        return Some(Vec::new());
    }
    content
        .split_whitespace()
        .map(|word| word.parse::<u64>().ok())
        .collect()
}

/// Formats one sequence as a file line, without the newline.
fn format_line(sequence: &[u64]) -> String {
    if sequence.is_empty() {
        return "-".to_owned();
    }
    let words: Vec<String> = sequence.iter().map(u64::to_string).collect();
    words.join(" ")
}

/// Appends `sequence` to the file unless it is already there, creating the file and directory.
pub(crate) fn record(path: &Path, name: &str, sequence: &[u64]) -> io::Result<()> {
    if read(path).iter().any(|known| known == sequence) {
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
    text.push_str(&format_line(sequence));
    text.push('\n');
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_round_trip() {
        for sequence in [vec![], vec![0], vec![1, 2, u64::MAX]] {
            assert_eq!(parse_line(&format_line(&sequence)), Some(sequence));
        }
    }

    #[test]
    fn comments_blanks_and_garbage_are_skipped() {
        assert_eq!(parse_line("# note"), None);
        assert_eq!(parse_line("   "), None);
        assert_eq!(parse_line("1 two 3"), None);
        assert_eq!(parse_line("4 5 # trailing"), Some(vec![4, 5]));
    }

    #[test]
    fn recording_creates_the_file_and_deduplicates() {
        let directory = std::env::temp_dir().join(format!("mt-proptest-{}", std::process::id()));
        let path = directory.join("nested").join("case.txt");
        record(&path, "case", &[1, 2]).unwrap();
        record(&path, "case", &[1, 2]).unwrap();
        record(&path, "case", &[]).unwrap();
        assert_eq!(read(&path), vec![vec![1, 2], vec![]]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains('\r'));
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_missing_file_has_no_sequences() {
        assert_eq!(
            read(Path::new("definitely/not/here.txt")),
            Vec::<Vec<u64>>::new()
        );
    }
}

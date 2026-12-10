//! The paths in prose, found by shape alone, so a page can offer each as
//! a link that opens it in Files: a prompt, a send's result, the command
//! a timer runs. A terminal's text has rules of its own for rows it
//! wrapped and paths an agent shortened (`areas/terminals`, `links`);
//! prose is read as written.
//!
//! A path begins a word with `/` or `~/` (after a space, the start, a
//! quote, a bracket, `=` or `,`) and runs over the characters a name is
//! made of. A `:12` or `:12:5` after it names a line and column. The
//! punctuation that ends a sentence after it is not its.
//!
//! A word like `/review` is a slash command an agent is told, not a path:
//! a path from the root has a second name (`/srv/ahjo`), a dot in its
//! name (`/x.md`), or names one of the root's usual folders (`/srv`,
//! `/tmp`). One from the home folder (`~/notes`) is always a path, opened
//! as written for the node to read `~` as its own home. A slash on its
//! own, `//`, and the slash inside a web address begin none, and a path
//! with spaces in it ends at the first.

use std::ops::Range;

/// What may stand before a path's first character.
const BEFORE: &str = " \t\n\"'`([{<=,";
/// Punctuation that ends a sentence rather than a path.
const TRAILING: &str = ".,;:!?)]}>'\"`";
/// The root's usual folders, a path on their own.
const ROOT_FOLDERS: &[&str] = &[
    "bin", "boot", "dev", "etc", "home", "lib", "media", "mnt", "opt", "proc", "root", "run",
    "sbin", "srv", "sys", "tmp", "usr", "var",
];

/// A path found in prose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The bytes it is written over, its line and column included.
    pub range: Range<usize>,
    /// The path as written, `~/` kept.
    pub path: String,
    /// The line named after it, from 1, and the column after that.
    pub line: Option<u32>,
    pub column: Option<u32>,
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || "._-~+@%=:/".contains(c)
}

/// The paths in `text`, in order.
pub fn find(text: &str) -> Vec<Found> {
    let mut found = vec![];
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let home = c == '~' && chars.get(i + 1).is_some_and(|n| n.1 == '/');
        let starts = (c == '/' || home) && (i == 0 || BEFORE.contains(chars[i - 1].1));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && name_char(chars[j].1) {
            j += 1;
        }
        let end = chars.get(j).map_or(text.len(), |c| c.0);
        if let Some(f) = read(&text[at..end], at, home) {
            found.push(f);
        }
        i = j;
    }
    found
}

/// The path written as `word` at byte `at`, if it is one.
fn read(word: &str, at: usize, home: bool) -> Option<Found> {
    let word = word.trim_end_matches(|c| TRAILING.contains(c));
    // A line, then a column, after the path.
    let mut path = word;
    let mut numbers = vec![];
    for _ in 0..2 {
        match path.rsplit_once(':') {
            Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
                numbers.insert(0, n.parse().ok()?);
                path = head;
            }
            _ => break,
        }
    }
    let path = path.trim_end_matches(|c| TRAILING.contains(c) && c != ':');
    let names: Vec<&str> = path
        .trim_start_matches('~')
        .split('/')
        .filter(|n| !n.is_empty())
        .collect();
    let last = names.last()?;
    let is_path = !path.contains("//")
        && !path.contains(':')
        && (home
            || names.len() > 1
            || last.contains('.')
            || ROOT_FOLDERS.contains(last)
            || path.ends_with('/'));
    if !is_path {
        return None;
    }
    let (line, column) = match numbers[..] {
        [line] => (Some(line), None),
        [line, column] => (Some(line), Some(column)),
        _ => (None, None),
    };
    let len = if line.is_some() {
        word.len()
    } else {
        path.len()
    };
    Some(Found {
        range: at..at + len,
        path: path.to_string(),
        line,
        column,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(text: &str) -> Vec<String> {
        find(text).into_iter().map(|f| f.path).collect()
    }

    #[test]
    fn a_path_is_a_word_that_begins_with_a_slash() {
        assert_eq!(
            paths("Run the sweep over /srv/ahjo and file what you find."),
            ["/srv/ahjo"]
        );
        assert_eq!(
            paths("Read /srv/ahjo/DESIGN.md, then (/tmp/out.txt)."),
            ["/srv/ahjo/DESIGN.md", "/tmp/out.txt"]
        );
        assert_eq!(paths("`/srv/x y` and dir=/var/log"), ["/srv/x", "/var/log"]);
        assert_eq!(paths("ÿ /srv/äö/ä.md"), ["/srv/äö/ä.md"]);
        assert_eq!(paths("/a/b,/c/d"), ["/a/b", "/c/d"]);
    }

    #[test]
    fn a_slash_command_is_not_a_path_but_a_root_folder_or_a_file_is() {
        assert!(paths("Run /review, then /compact and /loop 5m").is_empty());
        assert_eq!(paths("Look in /srv and /x.md"), ["/srv", "/x.md"]);
        assert_eq!(paths("the /notes/ folder"), ["/notes/"]);
    }

    #[test]
    fn a_path_from_home_is_one() {
        assert_eq!(
            paths("Write ~/report.md and ~/notes"),
            ["~/report.md", "~/notes"]
        );
        assert!(paths("about ~ and ~user").is_empty());
    }

    #[test]
    fn a_line_and_column_go_with_the_path() {
        let f = &find("see /etc/hosts:12:5, then")[0];
        assert_eq!(
            (f.path.as_str(), f.line, f.column),
            ("/etc/hosts", Some(12), Some(5))
        );
        assert_eq!(
            &"see /etc/hosts:12:5, then"[f.range.clone()],
            "/etc/hosts:12:5"
        );
        let f = &find("at ~/x.rs:7.")[0];
        assert_eq!(
            (f.path.as_str(), f.line, f.column),
            ("~/x.rs", Some(7), None)
        );
        let f = &find("in /srv/a.")[0];
        assert_eq!(f.range, 3..9);
    }

    #[test]
    fn a_slash_that_is_not_a_path_is_passed_over() {
        assert!(paths("see https://example.com/a/b and a/b, 1/2, / alone, //x").is_empty());
        assert!(paths("and/or").is_empty());
    }
}

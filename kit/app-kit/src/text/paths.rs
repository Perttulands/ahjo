//! The absolute paths in prose, found by shape alone, so a page can offer
//! each as a link that opens it in Files: a prompt, a send's result, the
//! command a timer runs. A terminal's text has rules of its own for rows
//! it wrapped and paths an agent shortened (`areas/terminals`, `links`);
//! prose is read as written.
//!
//! A path begins a word with `/` (after a space, the start, a quote, a
//! bracket or `=`) and runs over the characters a name is made of. The
//! punctuation that ends a sentence after it is not its, nor a `:12` or
//! `:12:5` naming a line. A slash on its own, `//`, and the slash inside a
//! web address begin none.

use std::ops::Range;

/// What may stand before a path's first slash.
const BEFORE: &str = " \t\n\"'`([{<=";
/// Punctuation that ends a sentence rather than a path.
const TRAILING: &str = ".,;:!?)]}>'\"`";

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || "._-~+@%,=:/".contains(c)
}

/// The byte ranges of the absolute paths in `text`, each without its line
/// and column.
pub fn absolute(text: &str) -> Vec<Range<usize>> {
    let mut found = vec![];
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let starts = c == '/' && (i == 0 || BEFORE.contains(chars[i - 1].1));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && name_char(chars[j].1) {
            j += 1;
        }
        let end = chars.get(j).map_or(text.len(), |c| c.0);
        let path = trimmed(&text[at..end]);
        if path.len() > 1 && !path.contains("//") {
            found.push(at..at + path.len());
        }
        i = j;
    }
    found
}

/// `path` without the punctuation after it, then without a `:12` or
/// `:12:5`.
fn trimmed(path: &str) -> &str {
    let mut path = path.trim_end_matches(|c| TRAILING.contains(c));
    for _ in 0..2 {
        if let Some((head, tail)) = path.rsplit_once(':')
            && !tail.is_empty()
            && tail.chars().all(|c| c.is_ascii_digit())
        {
            path = head;
        }
    }
    path.trim_end_matches(|c| TRAILING.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        absolute(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn a_path_is_a_word_that_begins_with_a_slash() {
        assert_eq!(
            found("Run the sweep over /srv/ahjo and file what you find."),
            ["/srv/ahjo"]
        );
        assert_eq!(
            found("Read /srv/ahjo/DESIGN.md, then (/tmp/out.txt)."),
            ["/srv/ahjo/DESIGN.md", "/tmp/out.txt"]
        );
        assert_eq!(found("/etc/hosts:12:5 says"), ["/etc/hosts"]);
        assert_eq!(found("`/srv/x y` and dir=/var/log"), ["/srv/x", "/var/log"]);
        assert_eq!(found("ÿ /srv/äö/ä.md"), ["/srv/äö/ä.md"]);
    }

    #[test]
    fn a_slash_that_is_not_a_path_is_passed_over() {
        assert!(found("see https://example.com/a/b and a/b, 1/2, / alone, //x").is_empty());
        assert!(found("and/or").is_empty());
    }
}

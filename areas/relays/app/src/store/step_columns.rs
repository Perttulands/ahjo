//! What a step's panel shows of how one attempt worked: which attempt is
//! shown, and where what came in stands in the brief it was sent.
use ahjo_relays_contract::AttemptInput;
use std::ops::Range;

/// What an input reads as in a brief: its path, or its text.
pub fn value(input: &AttemptInput) -> &str {
    if input.path.is_empty() {
        input.text.text.trim()
    } else {
        &input.path
    }
}

/// What a file or folder's text says beyond its path, if anything.
pub fn summary<'a>(path: &str, text: &'a str) -> Option<&'a str> {
    let words = text.trim();
    (!words.is_empty() && words != path.trim()).then_some(words)
}

/// Where each value stands in `text`, with the index of the value, in
/// order and none overlapping. A value under three characters marks
/// nothing: it would mark every word.
pub fn marks(text: &str, values: &[&str]) -> Vec<(Range<usize>, usize)> {
    let mut found: Vec<(Range<usize>, usize)> = Vec::new();
    for (index, value) in values.iter().enumerate().filter(|(_, v)| v.len() >= 3) {
        found.extend(
            text.match_indices(value)
                .map(|(at, v)| (at..at + v.len(), index)),
        );
    }
    // The longer first where two start together, then whatever an earlier
    // one already covers is left out.
    found.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut marks: Vec<(Range<usize>, usize)> = Vec::new();
    for (range, index) in found {
        if marks.last().is_none_or(|(last, _)| range.start >= last.end) {
            marks.push((range, index));
        }
    }
    marks
}

/// What Ahjo's frame around a brief holds, in a few words ("run, step,
/// seat, folders, how to answer"), read from the labels its lines begin
/// with.
pub fn frame_holds(frame: &str) -> String {
    const WORDS: [(&str, &str); 14] = [
        ("run:", "run"),
        ("step:", "step"),
        ("node:", "step"),
        ("seat:", "seat"),
        ("agent:", "agent"),
        ("harness:", "agent"),
        ("working directory:", "folders"),
        ("attempt directory:", "folders"),
        ("attempt artifact directory:", "folders"),
        ("context path", "folders"),
        ("cwd:", "folders"),
        ("relay bead:", "Bead"),
        ("starting commit:", "commit"),
        ("return ", "how to answer"),
    ];
    let mut holds: Vec<&str> = Vec::new();
    for line in frame.lines() {
        let line = line.trim_start().to_lowercase();
        let word = WORDS
            .iter()
            .find(|(start, _)| line.starts_with(start))
            .map(|(_, word)| *word)
            .or_else(|| {
                ["when finished", "output port:"]
                    .iter()
                    .any(|start| line.starts_with(start))
                    .then_some("how to answer")
            });
        if let Some(word) = word
            && !holds.contains(&word)
        {
            holds.push(word);
        }
    }
    holds.join(", ")
}

/// How many characters a line of the narrowest panel holds.
const LINE_CHARS: usize = 48;

/// As much of `text` as about `lines` lines of the narrowest panel hold:
/// its first `lines` lines, cut at a word once they hold more than that.
/// The whole text when it fits.
pub fn head(text: &str, lines: usize) -> &str {
    let text = text.trim_end();
    let by_lines = text
        .match_indices('\n')
        .nth(lines.saturating_sub(1))
        .map_or(text, |(at, _)| &text[..at]);
    let Some((cut, _)) = by_lines.char_indices().nth(lines * LINE_CHARS) else {
        return by_lines;
    };
    let shown = &by_lines[..cut];
    shown
        .rfind(char::is_whitespace)
        .map_or(shown, |at| &shown[..at])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_relays_contract::EvidenceText;

    /// A file output shows its summary under its path; a text that is
    /// only the path shows nothing more.
    #[test]
    fn a_file_shows_its_summary_but_not_its_path_again() {
        assert_eq!(
            summary("/w/report.md", "The report, 3 findings.\n"),
            Some("The report, 3 findings.")
        );
        assert_eq!(summary("/w/report.md", " /w/report.md\n"), None);
        assert_eq!(summary("/w/report.md", ""), None);
    }

    /// Every place an input stands is marked once, the longer value where
    /// two overlap, and a value too short to tell from a word is not.
    #[test]
    fn an_input_is_marked_wherever_it_stands() {
        let text = "Owning project: /srv/ahjo\nFix it in /srv/ahjo/kit.\nproject: /srv/ahjo";
        let marked: Vec<(&str, usize)> = marks(text, &["/srv/ahjo", "/srv/ahjo/kit", "it"])
            .into_iter()
            .map(|(r, i)| (&text[r], i))
            .collect();
        assert_eq!(
            marked,
            [("/srv/ahjo", 0), ("/srv/ahjo/kit", 1), ("/srv/ahjo", 0)]
        );
    }

    /// A folder comes in as its path; a text as its words.
    #[test]
    fn a_path_input_reads_as_its_path() {
        let mut input = AttemptInput {
            text: EvidenceText::of(" Fix it. \n"),
            ..AttemptInput::default()
        };
        assert_eq!(value(&input), "Fix it.");
        input.path = "/srv/ahjo".into();
        assert_eq!(value(&input), "/srv/ahjo");
    }

    /// The frame says what it holds by the labels of its lines, each once.
    #[test]
    fn the_frame_says_what_it_holds() {
        let frame = "Run: r\nStep: S (s)\nSeat: w\nAgent: plain\nWorking directory: /w\n\
            Attempt directory: /a\nRelay bead: b-1\nReturn all and only these ports\n\
            When finished, end your response";
        assert_eq!(
            frame_holds(frame),
            "run, step, seat, agent, folders, Bead, how to answer"
        );
    }

    /// A long text shows its first lines, or as many words as that many
    /// lines hold when its lines are long; a short one shows whole.
    #[test]
    fn a_long_text_shows_its_head() {
        assert_eq!(head("a\nb\nc\n", 2), "a\nb");
        assert_eq!(head("a\nb\n", 2), "a\nb");
        let words = "word ".repeat(40);
        let shown = head(&words, 1);
        assert!(
            shown.len() <= LINE_CHARS && shown.ends_with("word"),
            "{shown:?}"
        );
    }
}

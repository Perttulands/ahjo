//! What the attempts view shows (desk AH60, the mock in
//! `ahjo-k8fg`): each attempt's outputs as named things, rows of the same
//! name across the attempts, each attempt's own reason for its verdict, and
//! how many sit side by side at each zoom.

use ahjo_relays_contract::{AttemptOutput, StepAttempt};
use std::cmp::Ordering;

/// How a thing an attempt made is shown: text read in place, a picture,
/// a clip played in Files, or a file named with its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Text,
    Picture,
    Clip,
    Other,
}

/// One thing an attempt made: an output's own text, or a file it wrote
/// (alone, or one of a folder's).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    /// The file on the node; empty for an output's own text.
    pub path: String,
    /// An output's own text.
    pub text: String,
    /// A file's size, when its folder was listed.
    pub bytes: u64,
}

/// What reading a path on the node found.
#[derive(Clone, Debug, PartialEq)]
pub enum Looked {
    /// A folder and the files in it, by name.
    Folder(Vec<(String, u64)>),
    /// Not a folder: the path is a file.
    File,
}

/// The path an output names: its file or folder, or its text when that is
/// one absolute path alone (a relay's folder output written as text).
pub fn path_of(o: &AttemptOutput) -> Option<String> {
    if !o.path.is_empty() {
        return Some(o.path.clone());
    }
    let text = o.text.text.trim();
    let absolute = text.starts_with('/')
        || text.len() > 2
            && text.as_bytes()[1] == b':'
            && matches!(text.as_bytes()[2], b'\\' | b'/');
    (absolute && !text.contains('\n') && !o.text.truncated).then(|| text.to_owned())
}

/// The kind a file's name says it is.
pub fn kind_of(name: &str) -> Kind {
    if super::evidence::image_format(name).is_some() {
        return Kind::Picture;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("txt" | "md" | "json" | "csv" | "log" | "toml" | "yaml" | "yml" | "ndjson") => {
            Kind::Text
        }
        Some("mp4" | "webm" | "mov" | "m4v" | "mkv" | "ogv" | "avi") => Kind::Clip,
        _ => Kind::Other,
    }
}

fn name_in(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}

pub fn join(folder: &str, name: &str) -> String {
    let sep = if folder.contains('\\') && !folder.contains('/') {
        '\\'
    } else {
        '/'
    };
    format!("{}{sep}{name}", folder.trim_end_matches(['/', '\\']))
}

/// An attempt's things, and whether a path it names is still being read.
/// `looked` answers what reading a path found, `None` until it is read.
/// What an output is called: its label, else its port.
pub fn label_of(o: &AttemptOutput) -> &str {
    if o.label.is_empty() {
        &o.port_id
    } else {
        &o.label
    }
}

/// A folder's files that are shown: not the hidden ones.
pub fn shown(files: &[(String, u64)]) -> impl Iterator<Item = &(String, u64)> {
    files.iter().filter(|(n, _)| !n.starts_with('.'))
}

pub fn items<'a>(
    attempt: &StepAttempt,
    looked: impl Fn(&str) -> Option<&'a Looked>,
) -> (Vec<Item>, bool) {
    let mut items = Vec::new();
    let mut reading = false;
    for o in &attempt.outputs {
        let label = label_of(o);
        match path_of(o) {
            Some(path) => match looked(&path) {
                Some(Looked::Folder(files)) => {
                    items.extend(shown(files).map(|(name, bytes)| Item {
                        name: name.clone(),
                        kind: kind_of(name),
                        path: join(&path, name),
                        text: String::new(),
                        bytes: *bytes,
                    }));
                }
                Some(Looked::File) => items.push(Item {
                    name: name_in(&path).to_owned(),
                    kind: kind_of(&path),
                    path,
                    text: String::new(),
                    bytes: 0,
                }),
                None => reading = true,
            },
            None => items.push(Item {
                name: label.to_owned(),
                kind: Kind::Text,
                path: String::new(),
                text: o.text.text.clone(),
                bytes: 0,
            }),
        }
    }
    (items, reading)
}

/// One row: the things of one name, across the attempts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub kind: Kind,
    /// How many attempts made it.
    pub made: usize,
}

/// The rows the attempts' things make: text first, then pictures, then
/// other files, each by name with numbers in order (pose-2 before pose-10).
pub fn rows(lanes: &[Vec<Item>]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for lane in lanes {
        for item in lane {
            match rows.iter_mut().find(|r| r.name == item.name) {
                Some(r) => r.made += 1,
                None => rows.push(Row {
                    name: item.name.clone(),
                    kind: item.kind,
                    made: 1,
                }),
            }
        }
    }
    rows.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| natural(&a.name, &b.name)));
    rows
}

/// Names compared with their runs of digits as numbers.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    let t = s.trim_start_matches('0');
                    (t.len(), t.to_owned())
                };
                let o = number(&mut a).cmp(&number(&mut b));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.cmp(&y);
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// A text cut into its sentences, each with its ending.
pub fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let ends = matches!(c, '.' | '!' | '?')
            && bytes.get(end).is_none_or(|n| n.is_ascii_whitespace())
            || c == '\n';
        if ends {
            let s = text[start..end].trim();
            if !s.is_empty() {
                out.push(s);
            }
            start = end;
        }
    }
    let s = text[start..].trim();
    if !s.is_empty() {
        out.push(s);
    }
    out
}

/// The attempts' reasons as their heads say them: each its own, without
/// the sentences most of them share, and those said once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heads {
    pub own: Vec<String>,
    /// How many reasons say the shared sentences, of how many, and them.
    pub shared: Option<(usize, usize, String)>,
}

/// A sentence more than half the reasons say, in two or more, is said once
/// for all of them; a reason that would be left empty keeps its words.
pub fn heads(reasons: &[String]) -> Heads {
    let said: Vec<Vec<&str>> = reasons.iter().map(|r| sentences(r)).collect();
    let given = reasons.iter().filter(|r| !r.trim().is_empty()).count();
    let mut shared: Vec<&str> = Vec::new();
    let mut count = 0;
    for s in said.iter().flatten() {
        if shared.contains(s) {
            continue;
        }
        let n = said.iter().filter(|r| r.contains(s)).count();
        if n >= 2 && 2 * n > given {
            shared.push(s);
            count = count.max(n);
        }
    }
    let own = said
        .iter()
        .zip(reasons)
        .map(|(r, whole)| {
            let kept: Vec<&str> = r.iter().copied().filter(|s| !shared.contains(s)).collect();
            if kept.is_empty() {
                whole.trim().to_owned()
            } else {
                kept.join(" ")
            }
        })
        .collect();
    Heads {
        own,
        shared: (!shared.is_empty()).then(|| (count, given, shared.join(" "))),
    }
}

/// How many things sit side by side, from one to the most; the zoom steps
/// along these and skips a step that would draw the same.
pub const LADDER: [usize; 17] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 20, 24, 28, 32];

/// The narrowest a thing is drawn.
pub const NARROWEST: f32 = 52.;

/// How the attempts are laid out at a number across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One attempt per column, `shown` columns in view; the rest scroll
    /// across. Things of one name share a row.
    Lanes { shown: usize },
    /// Every attempt in view, each laid out as a sheet `per_lane` across.
    Sheets { per_lane: usize },
}

pub fn shape(across: usize, attempts: usize) -> Shape {
    let attempts = attempts.max(1);
    if attempts > 1 && across < 2 * attempts {
        Shape::Lanes {
            shown: across.clamp(1, attempts),
        }
    } else {
        Shape::Sheets {
            per_lane: (across / attempts).max(1),
        }
    }
}

/// The number across one zoom gesture of `steps` takes `across` to (up is
/// in: fewer, bigger), skipping steps that draw the same and never
/// narrower than [`NARROWEST`] in `width`.
pub fn zoomed(across: usize, attempts: usize, width: f32, steps: i32) -> usize {
    let widest = LADDER
        .iter()
        .copied()
        .filter(|n| width / *n as f32 >= NARROWEST)
        .max()
        .unwrap_or(1);
    // A narrower room than the number was chosen in holds it to the room.
    let mut at = across.min(widest);
    for _ in 0..steps.unsigned_abs() {
        let from = shape(at, attempts);
        let next = if steps > 0 {
            LADDER
                .iter()
                .rev()
                .copied()
                .find(|n| *n < at && shape(*n, attempts) != from)
        } else {
            LADDER
                .iter()
                .copied()
                .find(|n| *n > at && *n <= widest && shape(*n, attempts) != from)
        };
        match next {
            Some(n) => at = n,
            None => break,
        }
    }
    at
}

/// The number across that shows every attempt at once (Ctrl+0): all the
/// attempts side by side, or one attempt's things as a sheet that fits
/// `height` in `width`, pictures being `aspect` wide to tall.
pub fn fit(attempts: usize, things: usize, width: f32, height: f32, aspect: f32) -> usize {
    let widest = LADDER
        .iter()
        .copied()
        .filter(|n| width / *n as f32 >= NARROWEST)
        .max()
        .unwrap_or(1);
    if attempts > 1 {
        return LADDER
            .iter()
            .copied()
            .find(|n| *n >= attempts)
            .unwrap_or(widest)
            .min(widest)
            .max(1);
    }
    let things = things.max(1);
    LADDER
        .iter()
        .copied()
        .filter(|n| *n <= widest)
        .find(|n| {
            let tall = width / *n as f32 / aspect.max(0.1);
            things.div_ceil(*n) as f32 * tall <= height
        })
        .unwrap_or(widest)
}

/// The attempt `delta` lanes along from `at` that made `name`, held at the
/// ends; `at` itself when none further did.
pub fn along(lanes: &[Vec<Item>], at: usize, name: &str, delta: i32) -> usize {
    let made = |i: usize| {
        lanes
            .get(i)
            .is_some_and(|l| l.iter().any(|t| t.name == name))
    };
    let mut i = at as i64;
    loop {
        i += i64::from(delta.signum());
        if i < 0 || i >= lanes.len() as i64 {
            return at;
        }
        if made(i as usize) {
            return i as usize;
        }
    }
}

/// The picture row `delta` rows along from `name`, held at the ends.
pub fn picture_along(rows: &[Row], name: &str, delta: i32) -> Option<String> {
    let pictures: Vec<&Row> = rows.iter().filter(|r| r.kind == Kind::Picture).collect();
    let at = pictures.iter().position(|r| r.name == name)?;
    let to = (at as i64 + i64::from(delta)).clamp(0, pictures.len() as i64 - 1);
    Some(pictures[to as usize].name.clone())
}

/// A size at a glance: `812 B`, `70 KB`, `1.6 KB`, `112 MB`.
pub fn bytes_words(n: u64) -> String {
    match n {
        ..1000 => format!("{n} B"),
        1000..10_000 => format!("{:.1} KB", n as f64 / 1000.),
        10_000..1_000_000 => format!("{} KB", (n + 500) / 1000),
        1_000_000..10_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{} MB", (n + 500_000) / 1_000_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(label: &str, text: &str, path: &str) -> AttemptOutput {
        serde_json::from_value(serde_json::json!({
            "port_id": "out", "label": label, "kind": "text",
            "text": {"text": text, "bytes": text.len()}, "path": path,
        }))
        .unwrap()
    }
    fn attempt(outputs: Vec<AttemptOutput>) -> StepAttempt {
        serde_json::from_value(serde_json::json!({
            "attempt": 1, "status": "done", "started_seq": 1, "started_at": "",
            "outputs": outputs, "verdicts": [],
        }))
        .unwrap()
    }
    fn item(name: &str) -> Item {
        Item {
            name: name.into(),
            kind: kind_of(name),
            path: format!("/w/{name}"),
            text: String::new(),
            bytes: 0,
        }
    }

    #[test]
    fn a_folder_written_as_text_shows_its_files_and_text_stays_text() {
        let folder = "/runs/r/work/media/round-2";
        let a = attempt(vec![
            output("Round folder", &format!("{folder}\n"), ""),
            output("Verdict", "FAIL. Too dark.", ""),
        ]);
        let listed = Looked::Folder(vec![
            ("pose-1.png".into(), 10),
            ("NOTES.txt".into(), 452),
            (".hidden".into(), 1),
            ("fly.mp4".into(), 112_000_000),
        ]);
        let (none, reading) = items(&a, |_| None);
        assert!(reading);
        assert_eq!(
            none.len(),
            1,
            "the text output shows while the folder is read"
        );
        let (all, reading) = items(&a, |p| (p == folder).then_some(&listed));
        assert!(!reading);
        let named: Vec<_> = all.iter().map(|i| (i.name.as_str(), i.kind)).collect();
        assert_eq!(
            named,
            [
                ("pose-1.png", Kind::Picture),
                ("NOTES.txt", Kind::Text),
                ("fly.mp4", Kind::Clip),
                ("Verdict", Kind::Text),
            ]
        );
        assert_eq!(all[0].path, format!("{folder}/pose-1.png"));
        assert_eq!(
            path_of(&output("Verdict", "a /path in a sentence", "")),
            None
        );
        assert_eq!(
            path_of(&output("", r"C:\work\out", "")).as_deref(),
            Some(r"C:\work\out")
        );
    }

    #[test]
    fn rows_put_text_first_then_pictures_in_number_order_and_count_who_made_them() {
        let lanes = vec![
            vec![item("pose-10.png"), item("pose-2.png"), item("fly.mp4")],
            vec![item("NOTES.txt"), item("pose-2.png")],
        ];
        let rows = rows(&lanes);
        let names: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.made)).collect();
        assert_eq!(
            names,
            [
                ("NOTES.txt", 1),
                ("pose-2.png", 2),
                ("pose-10.png", 1),
                ("fly.mp4", 1)
            ]
        );
    }

    #[test]
    fn each_head_leads_with_its_own_defect_and_what_most_share_is_said_once() {
        let r = |s: &str| s.to_string();
        let reasons = [
            r("The GPU timing passes. Camera clearance is wrong."),
            r("The GPU timing passes. Canopy branches look broken."),
            r("The GPU timing passes. Branch prongs repeat."),
            r("Nothing above minor."),
        ];
        let h = heads(&reasons);
        assert_eq!(
            h.own,
            [
                "Camera clearance is wrong.",
                "Canopy branches look broken.",
                "Branch prongs repeat.",
                "Nothing above minor."
            ]
        );
        assert_eq!(h.shared, Some((3, 4, "The GPU timing passes.".into())));
        // Two of four is not most of them: each keeps its words.
        let h = heads(&[r("A. B."), r("A. C."), r("D."), r("E.")]);
        assert_eq!(h.shared, None);
        // A reason that is only the shared sentence keeps it.
        let h = heads(&[r("Same."), r("Same."), r("Same. Other.")]);
        assert_eq!(h.own, ["Same.", "Same.", "Other."]);
        assert_eq!(sentences("v1.2 is out. Next?"), ["v1.2 is out.", "Next?"]);
    }

    #[test]
    fn the_zoom_steps_only_where_the_layout_changes_and_holds_from_two_to_fifty() {
        // Four attempts: 1..4 across are lanes; past four, sheets per lane.
        assert_eq!(shape(4, 4), Shape::Lanes { shown: 4 });
        assert_eq!(shape(8, 4), Shape::Sheets { per_lane: 2 });
        assert_eq!(zoomed(4, 4, 1600., 1), 3);
        // Out from 4: 5, 6 and 7 still draw one per lane; 8 is the next change.
        assert_eq!(zoomed(4, 4, 1600., -1), 8);
        assert_eq!(zoomed(1, 4, 1600., 3), 1, "held at one");
        // Never narrower than a thing can be drawn.
        assert_eq!(zoomed(28, 1, 1600., -5), 28);
        assert_eq!(zoomed(28, 1, 1000., -1), 16);
        // Fit: every attempt side by side, or one attempt's fifty as a sheet.
        assert_eq!(fit(4, 10, 1600., 900., 16. / 9.), 4);
        assert_eq!(fit(20, 10, 1600., 900., 16. / 9.), 20);
        assert_eq!(fit(2, 2, 1600., 900., 16. / 9.), 2);
        let n = fit(1, 50, 1600., 860., 16. / 9.);
        assert!((8..=10).contains(&n), "fifty fit in view at {n} across");
    }

    #[test]
    fn the_keys_move_to_the_same_thing_in_another_attempt_or_another_picture() {
        let lanes = vec![
            vec![item("pose-1.png")],
            vec![item("NOTES.txt")],
            vec![item("pose-1.png"), item("pose-2.png")],
        ];
        assert_eq!(
            along(&lanes, 0, "pose-1.png", 1),
            2,
            "skips one that did not make it"
        );
        assert_eq!(along(&lanes, 2, "pose-1.png", 1), 2);
        let rows = rows(&lanes);
        assert_eq!(
            picture_along(&rows, "pose-1.png", 1).as_deref(),
            Some("pose-2.png")
        );
        assert_eq!(
            picture_along(&rows, "pose-1.png", -1).as_deref(),
            Some("pose-1.png")
        );
        assert_eq!(bytes_words(112_000_000), "112 MB");
        assert_eq!(bytes_words(1_600), "1.6 KB");
    }

    #[test]
    fn a_clip_is_its_own_kind_after_the_pictures() {
        assert_eq!(kind_of("flythrough.webm"), Kind::Clip);
        assert_eq!(kind_of("RUN.MP4"), Kind::Clip);
        assert!(Kind::Picture < Kind::Clip && Kind::Clip < Kind::Other);
    }
}

//! A name that fits the width it is laid out at: whole if it fits, else its
//! first words, `…` and its last words, as far as the room needs and no
//! further, so it grows back when its room does (AH63). Session names are
//! words joined by `-`; the first says the project, the last tell sessions
//! apart, and the middle gives way.
//!
//! [`words`] is the element; [`fit`] the cut it makes at a letter budget.
//! Rows are in the app's one monospaced family, so the budget is the room
//! over one letter's advance.

use gpui::{
    App, Bounds, Element, ElementId, FontWeight, GlobalElementId, Hsla, IntoElement, LayoutId,
    Pixels, ShapedLine, SharedString, Style, TextRun, Window, point, px, relative,
};

/// The cut [`fit`] makes in `name` for `max` letters: the end of the head
/// it keeps and the start of the tail, in bytes, `…` between; none if the
/// name fits whole.
fn cut(name: &str, max: usize) -> Option<(usize, usize)> {
    let len = name.chars().count();
    if len <= max || max < 2 {
        return None;
    }
    // Word starts and ends in bytes: `a-b-c` has words 0..1, 2..3, 4..5.
    let mut words = vec![];
    let mut start = 0;
    for (i, _) in name.match_indices('-') {
        words.push((start, i));
        start = i + 1;
    }
    words.push((start, name.len()));
    let count = |a: usize, b: usize| name[a..b].chars().count();
    for tail in [2, 1] {
        if words.len() <= tail {
            continue;
        }
        let tail_start = words[words.len() - tail].0;
        // At least one word is dropped, so the head ends before the tail's.
        for head in (1..words.len() - tail).rev() {
            let head_end = words[head - 1].1;
            if count(0, head_end) + 1 + count(tail_start, name.len()) <= max {
                return Some((head_end, tail_start));
            }
        }
    }
    // No whole words fit: the middle letters go.
    let keep = max - 1;
    let tail = keep / 2;
    let head = keep - tail;
    let byte = |n: usize| name.char_indices().nth(n).map_or(name.len(), |(i, _)| i);
    Some((byte(head), byte(len - tail)))
}

/// `name` cut to at most `max` letters, with the letters at `at` (character
/// indices into `name`, as a search marks them) where they stand in what
/// it keeps; letters cut away lose their mark.
pub fn fit(name: &str, max: usize, at: &[usize]) -> (String, Vec<usize>) {
    let Some((head, tail)) = cut(name, max) else {
        return (name.to_owned(), at.to_vec());
    };
    let kept = name[..head].chars().count();
    let from = name[..tail].chars().count();
    let marks = at
        .iter()
        .filter_map(|&i| match i {
            i if i < kept => Some(i),
            i if i >= from => Some(i - from + kept + 1),
            _ => None,
        })
        .collect();
    (format!("{}…{}", &name[..head], &name[tail..]), marks)
}

/// A name drawn in the text style it inherits, fitted to its laid-out width
/// by [`fit`], with the letters at `at` bold in `mark`. It asks for its
/// whole width and takes less when its row or its parent has less.
pub fn words(name: impl Into<SharedString>, at: Vec<usize>, mark: Hsla) -> Words {
    Words {
        name: name.into(),
        at,
        mark,
    }
}

pub struct Words {
    name: SharedString,
    at: Vec<usize>,
    mark: Hsla,
}

impl Words {
    fn shape(&self, label: SharedString, at: &[usize], window: &mut Window) -> ShapedLine {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let plain = style.to_run(0);
        let mut bold = plain.clone();
        bold.font.weight = FontWeight::BOLD;
        bold.color = self.mark;
        let mut runs: Vec<TextRun> = vec![];
        for (i, ch) in label.chars().enumerate() {
            let want = if at.contains(&i) { &bold } else { &plain };
            match runs.last_mut() {
                Some(r) if r.font == want.font && r.color == want.color => r.len += ch.len_utf8(),
                _ => runs.push(TextRun {
                    len: ch.len_utf8(),
                    ..want.clone()
                }),
            }
        }
        window.text_system().shape_line(label, size, &runs, None)
    }
}

impl IntoElement for Words {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Words {
    type RequestLayoutState = Pixels;
    type PrepaintState = ShapedLine;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Pixels) {
        let whole = self.shape(self.name.clone(), &[], window).width;
        let mut style = Style::default();
        // Its whole width, but never more than its parent's, and less when
        // a row it shares runs short.
        style.size.width = whole.into();
        style.max_size.width = relative(1.).into();
        style.min_size.width = px(0.).into();
        style.flex_shrink = 1.;
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), whole)
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        whole: &mut Pixels,
        window: &mut Window,
        _: &mut App,
    ) -> ShapedLine {
        let letters = self.name.chars().count().max(1);
        // Half a pixel of rounding is not a reason to cut.
        let max = if bounds.size.width + px(0.5) >= *whole {
            letters
        } else {
            let advance = *whole / letters as f32;
            (bounds.size.width / advance).floor() as usize
        };
        let (label, at) = fit(&self.name, max, &self.at);
        self.shape(label.into(), &at, window)
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Pixels,
        line: &mut ShapedLine,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lh = window.line_height();
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            let _ = line.paint(
                point(bounds.origin.x, bounds.origin.y),
                lh,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    fn name(n: &str, max: usize) -> String {
        fit(n, max, &[]).0
    }

    #[test]
    fn a_name_keeps_its_first_and_last_words_as_far_as_its_room_needs() {
        let n = "ahjo-move-fin-terminals";
        assert_eq!(name(n, 23), n);
        assert_eq!(name(n, 40), n);
        assert_eq!(name(n, 22), "ahjo…fin-terminals");
        assert_eq!(name(n, 18), "ahjo…fin-terminals");
        // Two last words no longer fit beside the first: the last alone.
        assert_eq!(name(n, 17), "ahjo…terminals");
        assert_eq!(name(n, 14), "ahjo…terminals");
        // No whole words fit: the middle letters go.
        assert_eq!(name(n, 9), "ahjo…nals");
        assert_eq!(name("averyveryverylongname", 8), "aver…ame");
        assert_eq!(name("ahjo-2", 22), "ahjo-2");
    }

    #[test]
    fn the_letters_that_found_a_name_stay_marked_where_it_keeps_them() {
        // "ahjo…fin-terminals": head and tail keep their letters, the
        // tail's moved up to after the ellipsis; the cut ones go.
        let (label, at) = fit("ahjo-move-fin-terminals", 22, &[0, 5, 10, 14]);
        assert_eq!(label, "ahjo…fin-terminals");
        assert_eq!(at, vec![0, 5, 9]);
        let chars: Vec<char> = label.chars().collect();
        assert_eq!((chars[0], chars[5], chars[9]), ('a', 'f', 't'));
        assert_eq!(fit("short", 22, &[1]), ("short".into(), vec![1]));
    }
}

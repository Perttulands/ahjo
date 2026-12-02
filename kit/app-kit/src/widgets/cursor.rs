//! The keyboard cursor of a page's list: Up and Down move it a row, Page Up
//! and Page Down a page, Home and End to the ends. It stops at the ends
//! rather than wrapping. With nothing chosen, End chooses the last row and
//! every other move the first.
//!
//! A page keeps what is chosen (an id, a path) and its rows in their shown
//! order; [`step`] says which row a key chooses next.

/// One move of the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// This many rows down (up when negative), stopping at the ends.
    By(isize),
    First,
    Last,
}

impl Step {
    /// The move an unmodified `key` (GPUI's name) makes in a list showing
    /// `page` rows at once, if it is one.
    pub fn of_key(key: &str, page: usize) -> Option<Step> {
        let page = page.max(1) as isize;
        Some(match key {
            "down" => Step::By(1),
            "up" => Step::By(-1),
            "pagedown" => Step::By(page),
            "pageup" => Step::By(-page),
            "home" => Step::First,
            "end" => Step::Last,
            _ => return None,
        })
    }
}

/// How many rows Page Up and Page Down move in a list `height` tall: one
/// fewer than fit, so the row last in view stays in view, and at least one.
pub fn page_rows(height: gpui::Pixels) -> usize {
    ((f32::from(height) / crate::theme::size::ROW).floor() as usize).max(2) - 1
}

/// [`page_rows`] for a list drawn in `scroll` whose rows are not one
/// [`ROW`](crate::theme::size::ROW) tall: as many as fit at the drawn rows'
/// mean pitch, one fewer, and at least one. One before the list is drawn.
pub fn page_in(scroll: &gpui::ScrollHandle) -> usize {
    // Rows that take room; an empty child, such as a placeholder, is none.
    let rows: Vec<_> = (0..scroll.children_count())
        .filter_map(|i| scroll.bounds_for_item(i))
        .filter(|b| b.size.height > gpui::px(0.))
        .collect();
    let (Some(top), Some(bottom)) = (
        rows.iter().map(|b| b.top()).min(),
        rows.iter().map(|b| b.bottom()).max(),
    ) else {
        return 1;
    };
    let pitch = f32::from(bottom - top) / rows.len() as f32;
    if pitch <= 0. {
        return 1;
    }
    ((f32::from(scroll.bounds().size.height) / pitch).floor() as usize).max(2) - 1
}

/// The row of `order` that `step` from `at` chooses; `None` when the list
/// is empty. An `at` no longer in the list counts as nothing chosen.
pub fn step<T: Clone + PartialEq>(order: &[T], at: Option<&T>, step: Step) -> Option<T> {
    let last = order.len().checked_sub(1)?;
    let at = at.and_then(|a| order.iter().position(|o| o == a));
    let to = match (step, at) {
        (Step::First, _) | (Step::By(_), None) => 0,
        (Step::Last, _) => last,
        (Step::By(by), Some(i)) => i.saturating_add_signed(by).min(last),
    };
    Some(order[to].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_stop_at_the_ends_and_start_from_the_first() {
        let rows = ["a", "b", "c", "d"];
        let at = |a: Option<&'static str>, key: &str| {
            step(&rows, a.as_ref(), Step::of_key(key, 2).unwrap())
        };
        assert_eq!(at(Some("b"), "down"), Some("c"));
        assert_eq!(at(Some("d"), "down"), Some("d"));
        assert_eq!(at(Some("a"), "up"), Some("a"));
        assert_eq!(at(Some("a"), "pagedown"), Some("c"));
        assert_eq!(at(Some("b"), "pageup"), Some("a"));
        assert_eq!(at(Some("c"), "pagedown"), Some("d"));
        assert_eq!(at(Some("b"), "end"), Some("d"));
        assert_eq!(at(Some("c"), "home"), Some("a"));
        assert_eq!(at(None, "down"), Some("a"));
        assert_eq!(at(None, "up"), Some("a"));
        assert_eq!(at(None, "end"), Some("d"));
        assert_eq!(at(Some("gone"), "up"), Some("a"));
        assert_eq!(step::<&str>(&[], None, Step::By(1)), None);
        assert_eq!(Step::of_key("left", 2), None);
    }
}

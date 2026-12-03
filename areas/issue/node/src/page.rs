//! A list's pages: what `issue_list` and `issue_search` answer at a time.
//! Items run by project in configuration order, then by id, so a page
//! boundary is a place in that order that edits do not move: an item that
//! changes keeps its place, and nothing is shown twice or skipped except an
//! item created behind the cursor.

use std::cmp::Ordering;

use ahjo_core::Error;
use ahjo_issue_contract::{BAD_REQUEST, INVALID_CURSOR, Listed};

/// Items on a page when the caller names no limit.
pub const LIMIT: u32 = 100;
/// The most items one page holds.
pub const MOST: u32 = 500;

/// The limit a caller asked for, or [`LIMIT`].
pub fn limit(given: Option<u32>) -> Result<usize, Error> {
    match given.unwrap_or(LIMIT) {
        0 => Err(Error::new(
            BAD_REQUEST,
            format!("limit is how many items a page holds: 1 to {MOST}"),
        )),
        n if n > MOST => Err(Error::new(
            BAD_REQUEST,
            format!("limit {n} is over {MOST}; give at most {MOST} and follow next_cursor"),
        )),
        n => Ok(n as usize),
    }
}

/// Puts each project's items in page order and counts them, then keeps
/// only the page after `cursor` of at most `limit` items. Answers where the
/// next page starts, if any items are left.
pub fn page(
    projects: &mut [Listed],
    limit: usize,
    cursor: Option<&str>,
) -> Result<Option<String>, Error> {
    for listed in projects.iter_mut() {
        listed.items.sort_by(|a, b| natural(&a.id, &b.id));
        listed.total = listed.items.len();
    }
    let after = match cursor {
        None => None,
        Some(cursor) => {
            let expired = || {
                Error::new(
                    INVALID_CURSOR,
                    format!(
                        "{cursor:?} is not a cursor this listing gave, or its project is gone; \
                         list again without cursor"
                    ),
                )
            };
            let (id, project) = cursor.split_once(' ').ok_or_else(expired)?;
            let at = projects
                .iter()
                .position(|listed| listed.project == project)
                .ok_or_else(expired)?;
            Some((at, id.to_owned()))
        }
    };
    let mut left = limit;
    let mut last: Option<(String, String)> = None;
    let mut more = false;
    for (at, listed) in projects.iter_mut().enumerate() {
        let mut items = std::mem::take(&mut listed.items);
        match &after {
            Some((start, _)) if at < *start => items.clear(),
            Some((start, id)) if at == *start => {
                items.retain(|item| natural(&item.id, id) == Ordering::Greater)
            }
            _ => {}
        }
        if items.len() > left {
            more = true;
            items.truncate(left);
        }
        left -= items.len();
        if let Some(item) = items.last() {
            last = Some((item.id.clone(), listed.project.clone()));
        }
        listed.items = items;
    }
    Ok(last
        .filter(|_| more)
        .map(|(id, project)| format!("{id} {project}")))
}

/// Ids in the order people count them: `x-2` before `x-10`, `o/r#9` before
/// `o/r#10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let (run_a, rest_a) = run(a);
        let (run_b, rest_b) = run(b);
        let digits = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        let order = if digits(run_a) && digits(run_b) {
            let (ta, tb) = (run_a.trim_start_matches('0'), run_b.trim_start_matches('0'));
            ta.len()
                .cmp(&tb.len())
                .then_with(|| ta.cmp(tb))
                .then_with(|| run_a.len().cmp(&run_b.len()))
        } else {
            run_a.cmp(run_b)
        };
        if order != Ordering::Equal {
            return order;
        }
        (a, b) = (rest_a, rest_b);
    }
}

/// The first run of digits or of other characters, and what follows it.
fn run(s: &str) -> (&str, &str) {
    let is_digit = s.starts_with(|c: char| c.is_ascii_digit());
    let end = s
        .find(|c: char| c.is_ascii_digit() != is_digit)
        .unwrap_or(s.len());
    s.split_at(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_issue_contract::Line;

    fn listed(project: &str, ids: &[&str]) -> Listed {
        Listed {
            project: project.into(),
            items: ids
                .iter()
                .map(|id| Line {
                    id: (*id).into(),
                    ..Line::default()
                })
                .collect(),
            ..Listed::default()
        }
    }

    fn ids(projects: &[Listed]) -> Vec<String> {
        projects
            .iter()
            .flat_map(|p| p.items.iter().map(|i| i.id.clone()))
            .collect()
    }

    #[test]
    fn ids_count_as_people_count() {
        let mut all = ["x-10", "x-2", "x-2.10", "x-2.9", "o/r#10", "o/r#9", "x-a"];
        all.sort_by(|a, b| natural(a, b));
        assert_eq!(
            all,
            ["o/r#9", "o/r#10", "x-2", "x-2.9", "x-2.10", "x-10", "x-a"]
        );
    }

    #[test]
    fn every_item_is_on_exactly_one_page_with_its_project_s_total() {
        let lists = || {
            vec![
                listed("/a", &["a-3", "a-1", "a-2"]),
                listed("/empty", &[]),
                listed("/b", &["b-1", "b-10", "b-2", "b-3"]),
            ]
        };
        for size in 1..=8 {
            let mut seen = Vec::new();
            let mut cursor = None;
            let mut pages = 0;
            loop {
                let mut projects = lists();
                let next = page(&mut projects, size, cursor.as_deref()).unwrap();
                assert_eq!(
                    projects.iter().map(|p| p.total).collect::<Vec<_>>(),
                    [3, 0, 4],
                    "totals stay on every page"
                );
                assert!(ids(&projects).len() <= size);
                seen.extend(ids(&projects));
                pages += 1;
                match next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            assert_eq!(
                seen,
                ["a-1", "a-2", "a-3", "b-1", "b-2", "b-3", "b-10"],
                "page size {size}"
            );
            assert_eq!(pages, 7_usize.div_ceil(size), "no empty last page");
        }
    }

    #[test]
    fn a_cursor_survives_edits_between_pages() {
        let mut first = vec![listed("/a", &["a-1", "a-2", "a-3", "a-4"])];
        let cursor = page(&mut first, 2, None).unwrap().unwrap();
        assert_eq!(ids(&first), ["a-1", "a-2"]);
        // a-2 closed and gone from the filter, a-0 made behind the cursor.
        let mut second = vec![listed("/a", &["a-0", "a-1", "a-3", "a-4", "a-5"])];
        assert_eq!(page(&mut second, 5, Some(&cursor)).unwrap(), None);
        assert_eq!(ids(&second), ["a-3", "a-4", "a-5"]);
    }

    #[test]
    fn a_wrong_cursor_or_limit_is_refused_by_name() {
        let mut projects = vec![listed("/a", &["a-1"])];
        for cursor in ["no-space", "a-1 /gone"] {
            let error = page(&mut projects, 5, Some(cursor)).unwrap_err();
            assert_eq!(error.code, INVALID_CURSOR, "{cursor}");
        }
        assert_eq!(limit(Some(0)).unwrap_err().code, BAD_REQUEST);
        assert_eq!(limit(Some(MOST + 1)).unwrap_err().code, BAD_REQUEST);
        assert_eq!(limit(None).unwrap(), LIMIT as usize);
    }
}

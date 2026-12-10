//! Journeys through the window against a brain of the test's own: what
//! opens over the sky closes one at a time, and nothing at the top covers
//! the search, however narrow the window.

use super::*;
use ahjo_testkit::app::{bounds, click, until};
use gpui::{TestAppContext, VisualTestContext, size};
use std::path::Path;

/// A brain of a few pages in two subjects, linked, in a folder of the
/// test's own; its settings and cache beside it.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ahjo-brain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let pages = [
        ("sea", ["Tides", "Kelp", "Knots"]),
        ("wood", ["Birch", "Resin", "Axes"]),
    ];
    for (subject, titles) in pages {
        let folder = dir.join("brain/knowledge").join(subject);
        std::fs::create_dir_all(&folder).unwrap();
        for title in titles {
            let text = format!(
                "---\nsummary: What we know of {title}\n---\n# {title}\n\nSee [[tides]], [[birch]] and [[kelp]].\n"
            );
            std::fs::write(folder.join(format!("{}.md", title.to_lowercase())), text).unwrap();
        }
    }
    dir
}

/// Brain in a test window `w` wide, on the brain in `dir`, reading `open`
/// once it has come.
fn open<'a>(
    dir: &Path,
    w: f32,
    read: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Entity<BrainApp>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_global(Theme::default());
        field::bind_keys(cx);
    });
    let start = Start {
        place: Where {
            brain: Some(dir.join("brain")),
            // Nothing answers there: the search matches titles here.
            citadel: "http://127.0.0.1:1".into(),
            cache: Some(dir.join("cache")),
            from: None,
        },
        from: None,
        settings: SettingsFile::load(Some(dir.join("settings.json"))),
        query: None,
        open: read.map(str::to_string),
        bench: None,
    };
    let (app, cx) = cx.add_window_view(move |window, cx| BrainApp::new(start, window, cx));
    cx.simulate_resize(size(px(w), px(768.)));
    until(cx, "the sky", |cx| {
        app.read_with(cx, |a, _| {
            a.data.is_some() && (read.is_none() || a.reading.is_some())
        })
    });
    (app, cx)
}

fn shown(cx: &mut VisualTestContext, selector: &str) -> gpui::Bounds<Pixels> {
    let mut at = None;
    until(cx, &format!("{selector} on screen"), |cx| {
        at = bounds(cx, selector);
        at.is_some()
    });
    at.unwrap()
}

fn gone(cx: &mut VisualTestContext, selector: &str) {
    until(cx, &format!("{selector} gone"), |cx| {
        bounds(cx, selector).is_none()
    });
}

/// Escape closes what opened last, and only that: the theme picker over
/// the page read, then the menu of the folded actions, then the page.
#[gpui::test]
fn escape_closes_only_the_top(cx: &mut TestAppContext) {
    let dir = scratch("escape");
    let (app, cx) = open(&dir, 1024., Some("knowledge/sea/tides.md"), cx);
    let reading = |cx: &mut VisualTestContext| app.read_with(cx, |a, _| a.reading.is_some());

    cx.simulate_keystrokes("ctrl-t");
    shown(cx, "theme-picker");
    cx.simulate_keystrokes("escape");
    gone(cx, "theme-picker");
    assert!(reading(cx), "the page stays while the picker closes");

    // Narrow beside the page, the actions fold into one chip and its menu.
    click(cx, "more");
    shown(cx, "menu-row-0");
    cx.simulate_keystrokes("escape");
    gone(cx, "menu-row-0");
    assert!(reading(cx), "the page stays while the menu closes");

    cx.simulate_keystrokes("escape");
    until(cx, "the page to close", |cx| !reading(cx));
    let _ = std::fs::remove_dir_all(dir);
}

/// Started in a theme asked for (`--theme`) with none kept, the picker
/// closed without a choice leaves the app in that theme, not Swarm's.
#[gpui::test]
fn the_picker_closed_keeps_the_theme_asked_for(cx: &mut TestAppContext) {
    let dir = scratch("theme-asked");
    let (_app, cx) = open(&dir, 1920., None, cx);
    let swarms = theme_picker::drawn(None).direction;
    let asked = *Direction::ALL.iter().find(|d| **d != swarms).unwrap();
    cx.update(|_, cx| cx.set_global(Theme::new(asked)));
    cx.simulate_keystrokes("ctrl-t");
    shown(cx, "theme-picker");
    cx.simulate_keystrokes("escape");
    gone(cx, "theme-picker");
    assert_eq!(cx.update(|_, cx| theme(cx).direction), asked);
    let _ = std::fs::remove_dir_all(dir);
}

/// However wide the window, with a page read or not, the actions at the
/// top and what they open stand clear of the search.
#[gpui::test]
fn nothing_covers_the_search(cx: &mut TestAppContext) {
    let dir = scratch("search");
    let (app, cx) = open(&dir, 1920., None, cx);
    let open_page = |cx: &mut VisualTestContext, read: bool| {
        app.update(cx, |a, cx| match read {
            true => a.open(0, cx),
            false => a.close(cx),
        });
    };
    for read in [false, true] {
        open_page(cx, read);
        for w in (800..=1920).step_by(40) {
            cx.simulate_resize(size(px(w as f32), px(768.)));
            cx.run_until_parked();
            let search = shown(cx, "search");
            let actions = shown(cx, "actions");
            assert!(
                !search.intersects(&actions),
                "at {w} px, reading {read}: the actions {actions:?} cover the search {search:?}"
            );
        }
    }
    // The narrowest beside a page: what the folded chip opens stands
    // clear of the search too.
    cx.simulate_resize(size(px(1024.), px(768.)));
    click(cx, "more");
    let menu = shown(cx, "popup");
    let search = shown(cx, "search");
    assert!(
        !search.intersects(&menu),
        "the menu {menu:?} covers the search {search:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A note shows the close every surface shows, at its card's top right
/// beside its head: it closes the note and only the note, as a press
/// beside the card does, and the page read stays.
#[gpui::test]
fn a_notes_close_closes_the_note_only(cx: &mut TestAppContext) {
    let dir = scratch("note-close");
    let (app, cx) = open(&dir, 1440., Some("knowledge/sea/tides.md"), cx);
    let state = |cx: &mut VisualTestContext| {
        app.read_with(cx, |a, _| (a.note.is_some(), a.reading.is_some()))
    };
    for by_close in [true, false] {
        cx.simulate_keystrokes("ctrl-n");
        let card = shown(cx, "note-card");
        let close = shown(cx, "note-close");
        assert!(
            card.contains(&close.center()) && close.center().x > card.center().x,
            "the close stands in the note's card, on its right: {close:?} in {card:?}"
        );
        assert!(
            close.origin.y - card.origin.y < close.size.height,
            "the close stands at the card's top, beside the head"
        );
        if by_close {
            click(cx, "note-close");
        } else {
            let beside = card.origin - gpui::point(px(10.), px(10.));
            cx.simulate_click(beside, gpui::Modifiers::default());
        }
        gone(cx, "note-card");
        assert_eq!(
            state(cx),
            (false, true),
            "the note closes and the page read stays"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The inbox's list walks a page at a time, as many rows as it shows less
/// one, its label no row, and Home and End reach its ends.
#[gpui::test]
fn the_inbox_pages_by_what_it_shows(cx: &mut TestAppContext) {
    let dir = scratch("inbox-pages");
    let inbox = dir.join("brain").join(front::INBOX);
    std::fs::create_dir_all(&inbox).unwrap();
    for i in 0..40 {
        let text = format!("---\nsummary: Note {i}\n---\n# Note {i:02}\n\nCaught.\n");
        std::fs::write(inbox.join(format!("note-{i:02}.md")), text).unwrap();
    }
    let (app, cx) = open(&dir, 1200., None, cx);
    app.update(cx, |a, cx| {
        a.beside_actions(cx, |a, spot, _, cx| a.toggle_inbox(spot, cx))
    });
    shown(cx, "inbox-list");
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext| {
        app.read_with(cx, |a, _| {
            let rows = a.inbox_rows();
            let child = views::inbox_child(&rows);
            (
                a.inbox,
                rows.len(),
                ahjo_app_kit::widgets::cursor::page_in(&a.inbox_scroll, (0..rows.len()).map(child)),
            )
        })
    };
    let (first, n, page) = at(cx);
    assert_eq!(first, Some(0));
    assert!(
        page > 1 && page + 1 < n,
        "the list shows some of {n} rows: {page}"
    );
    // The rows, all one height, go a row's pitch apart; the label above
    // them is shorter and no row, so it moves the page by nothing.
    let fits = app.read_with(cx, |a, _| {
        let s = &a.inbox_scroll;
        let (row, next) = (s.bounds_for_item(1).unwrap(), s.bounds_for_item(2).unwrap());
        f32::from(s.bounds().size.height) / f32::from(next.top() - row.top())
    });
    assert_eq!(page, (fits.floor() as usize).max(2) - 1, "a page of rows");
    cx.simulate_keystrokes("pagedown");
    assert_eq!(at(cx).0, Some(page), "one page down");
    cx.simulate_keystrokes("end");
    assert_eq!(at(cx).0, Some(n - 1));
    cx.simulate_keystrokes("pageup");
    assert_eq!(at(cx).0, Some(n - 1 - page), "one page up");
    cx.simulate_keystrokes("home");
    assert_eq!(at(cx).0, Some(0));
    let _ = std::fs::remove_dir_all(dir);
}

/// The inbox opens from what opened it: the chip pressed, or the actions
/// row for its key. Open, it shows a note caught after it opened.
#[gpui::test]
fn the_inbox_updates_while_open(cx: &mut TestAppContext) {
    let dir = scratch("inbox-live");
    let inbox = dir.join("brain").join(front::INBOX);
    std::fs::create_dir_all(&inbox).unwrap();
    let note = |i: usize| {
        let text = format!("---\nsummary: Note {i}\n---\n# Note {i}\n\nCaught.\n");
        std::fs::write(inbox.join(format!("note-{i}.md")), text).unwrap();
    };
    note(0);
    let (app, cx) = open(&dir, 1400., None, cx);
    let chip = shown(cx, "inbox");
    click(cx, "inbox");
    shown(cx, "inbox-list");
    let list = shown(cx, "popup");
    assert!(
        (list.top() - chip.bottom()).abs() <= px(1.)
            && list.left() < chip.right()
            && list.right() > chip.left(),
        "{list:?} hangs from the chip {chip:?}"
    );
    let rows = |cx: &mut VisualTestContext| app.read_with(cx, |a, _| a.inbox_rows().len());
    until(cx, "the one note", |cx| rows(cx) == 1);

    // A note caught elsewhere, the brain's index moved: the open list
    // shows it, and stays open.
    note(1);
    std::fs::create_dir_all(dir.join("brain/.git")).unwrap();
    std::fs::write(dir.join("brain/.git/index"), b"moved").unwrap();
    app.update(cx, |a, cx| a.look_again(cx));
    until(cx, "both notes listed", |cx| rows(cx) == 2);
    assert!(bounds(cx, "inbox-list").is_some(), "the list stayed open");

    // Its key toggles it, and opens it beside the actions row.
    cx.simulate_keystrokes("ctrl-i");
    gone(cx, "inbox-list");
    cx.simulate_keystrokes("ctrl-i");
    shown(cx, "inbox-list");
    let actions = shown(cx, "actions");
    let list = shown(cx, "popup");
    assert!(
        (list.top() - actions.bottom()).abs() <= px(1.),
        "{list:?} hangs from the actions {actions:?}"
    );
}

//! What AH88 decided: an ask's pictures one at a time with the strip, or
//! all in one view, switched where the pictures are and kept. In the
//! grid the arrows move through the pictures in both directions, Enter
//! opens the lit one and Escape goes back to all of them.

mod support;

use ahjo_app_desk::desk::Pictures;
use serde_json::{Value, json};
use support::*;

/// An ask with `n` pictures, each its own.
fn many(id: &str, n: usize) -> Value {
    let mut ask = picture_ask(id);
    ask["media"] = Value::Array(
        (1..=n)
            .map(|i| json!({"id": format!("m{i}"), "path": "slate.png", "caption": format!("Picture {i}")}))
            .collect(),
    );
    ask
}

#[gpui::test]
fn all_in_one_view_moves_by_the_arrows_opens_and_goes_back(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![many("AH1", 10)]);
    let dir = scratch("all-in-view");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    assert!(
        cx.debug_bounds("all").is_none(),
        "one at a time is today's way"
    );

    click(cx, "pictures-all");
    assert!(
        cx.debug_bounds("all").is_some(),
        "every picture in one view"
    );
    assert!(cx.debug_bounds("all-9").is_some(), "the tenth too");
    assert_eq!(
        app.read_with(cx, |a, _| a.config.pictures),
        Pictures::All,
        "the choice is kept with the settings"
    );

    let cols = app.read_with(cx, |a, _| a.grid_cols.get());
    assert!(cols > 1 && cols < 10, "rows of several: {cols}");
    let item = |cx: &mut gpui::VisualTestContext| app.read_with(cx, |a, _| a.view.item);
    cx.simulate_keystrokes("right");
    assert_eq!(item(cx), 1);
    cx.simulate_keystrokes("down");
    assert_eq!(item(cx), 1 + cols, "a row down, the same column");
    cx.simulate_keystrokes("up up");
    assert_eq!(item(cx), 1, "stops at the top row");

    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("all").is_none(), "the lit one opened");
    assert_eq!(item(cx), 1);
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("all").is_some(), "back to all of them");

    click(cx, "all-4");
    assert!(cx.debug_bounds("all").is_none(), "a click opens one");
    assert_eq!(item(cx), 4);

    click(cx, "pictures-one");
    assert_eq!(app.read_with(cx, |a, _| a.config.pictures), Pictures::One);
    assert!(cx.debug_bounds("all").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

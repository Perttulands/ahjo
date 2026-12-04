//! What AH42 decided for the surface: keep, lose or unclear stamped on a
//! spot from the right-click menu, the agent's reply at his pin with the
//! round before under a held pin, and two pictures compared the way the
//! ask says (swiped, faded or side by side).

mod support;

use ahjo_app_desk::model::{Compare, Stamp};
use gpui::{Modifiers, MouseButton};
use serde_json::{Value, json};
use support::*;

/// An ask showing two takes, compared as `compare` says.
fn two_takes(id: &str, compare: Option<&str>) -> Value {
    let mut ask = picture_ask(id);
    ask["media"] = json!([
        {"id": "m1", "path": "moss.png", "caption": "Moss"},
        {"id": "m2", "path": "ember.png", "caption": "Ember"},
    ]);
    if let Some(c) = compare {
        ask["compare"] = json!(c);
    }
    ask
}

/// Where a spot of the picture in front is on the window, in the
/// platform's pixels.
fn on_picture(
    app: &gpui::Entity<ahjo_app_desk::app::DeskApp>,
    cx: &mut gpui::VisualTestContext,
    p: [f32; 2],
) -> gpui::Point<gpui::Pixels> {
    let ui = cx.update(|w, _| w.ui_scale());
    let b = app
        .read_with(cx, |a, _| a.drawn_at.borrow().first().copied().flatten())
        .expect("the picture is drawn");
    gpui::point(
        (b.origin.x + b.size.width * p[0]) * ui,
        (b.origin.y + b.size.height * p[1]) * ui,
    )
}

/// Keep, Lose and Unclear are the menu's first rows on a picture, and one
/// stamps that spot at once, in the store's shape, without opening a note.
#[gpui::test]
fn a_stamp_is_the_first_thing_a_right_click_offers(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![picture_ask("AH1")]);
    let dir = scratch("stamp");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    let at = on_picture(&app, cx, [0.3, 0.6]);
    right_click(cx, at);
    let row = |cx: &mut gpui::VisualTestContext, name: &'static str| {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is offered"))
            .origin
            .y
    };
    let keep = row(cx, "menu-label-Keep this");
    assert!(keep < row(cx, "menu-label-Lose this"));
    assert!(row(cx, "menu-label-Unclear") < row(cx, "menu-label-Note here"));
    click(cx, "menu-label-Lose this");
    let marks = app.read_with(cx, |a, _| a.marks());
    assert_eq!(marks.len(), 1);
    let m = &marks[0];
    assert_eq!((m.kind.as_str(), m.stamp), ("stamp", Some(Stamp::Lose)));
    assert!(
        (m.points[0][0] - 0.3).abs() < 0.02 && (m.points[0][1] - 0.6).abs() < 0.02,
        "where he clicked: {:?}",
        m.points
    );
    assert!(
        cx.debug_bounds("note-card").is_none(),
        "no words are asked for"
    );
    // A right click on it is on the mark: it can be written on or removed.
    right_click(cx, at);
    click(cx, "menu-label-Remove mark 1");
    assert!(app.read_with(cx, |a, _| a.marks().is_empty()));
    let _ = std::fs::remove_dir_all(dir);
}

/// On round 2, the agent's reply stands at his round 1 pin, and holding the
/// pin shows the round before there until it is let go.
#[gpui::test]
fn the_reply_stands_at_his_pin_and_a_held_pin_shows_the_round_before(
    cx: &mut gpui::TestAppContext,
) {
    let mut before = picture_ask("AH2");
    let pin = json!({"id": "d1", "media": "m1", "kind": "pin", "points": [[0.25, 0.5]], "text": "The hill edge is muddy"});
    before["marks"] = json!([pin]);
    before["status"] = json!("answered");
    let mut ask = picture_ask("AH2");
    ask["round"] = json!(2);
    ask["asked_by"] = json!("korpi-art");
    ask["history"] = json!([before]);
    ask["replies"] = json!([{
        "mark": "d1", "text": "Sharpened the ridge", "done": true, "was": pin, "media": "m1",
    }]);
    let desk = FakeDesk::start(vec![ask]);
    let dir = scratch("reply");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("reply-card-d1").expect("the reply's card");
    let stage = cx.debug_bounds("stage").expect("the stage");
    assert!(stage.contains(&card.origin), "on the picture");
    let at = on_picture(&app, cx, [0.25, 0.5]);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        app.read_with(cx, |a, _| a.lens.clone()),
        Some("d1".to_string()),
        "held, the pin shows the round before"
    );
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(app.read_with(cx, |a, _| a.lens.clone()), None, "let go");
    // A press on it is not a drag of the picture.
    assert!(app.read_with(cx, |a, _| a.held.is_none()));
    let _ = std::fs::remove_dir_all(dir);
}

/// Two replies whose pins stand close each keep their card in sight: no
/// card lies over the other or over a pin.
#[gpui::test]
fn replies_at_close_pins_do_not_cover_each_other(cx: &mut gpui::TestAppContext) {
    let pin = |id: &str, at: [f64; 2], said: &str| json!({"id": id, "media": "m1", "kind": "pin", "points": [at], "text": said});
    let (one, two) = (
        pin("d1", [0.45, 0.62], "The hill edge is muddy here"),
        pin("d2", [0.8, 0.4], "The trees crowd the sun"),
    );
    let mut before = picture_ask("AH5");
    before["marks"] = json!([one, two]);
    before["status"] = json!("answered");
    let mut ask = picture_ask("AH5");
    ask["round"] = json!(2);
    ask["history"] = json!([before]);
    ask["replies"] = json!([
        {"mark": "d1", "done": true, "was": one, "media": "m1",
         "text": "Sharpened the ridge and lifted the path a stop. Hold the pin to see how it was."},
        {"mark": "d2", "done": false, "was": two, "media": "m1",
         "text": "Kept them: they frame the sun from the path."},
    ]);
    let desk = FakeDesk::start(vec![ask]);
    let dir = scratch("replies-apart");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    cx.run_until_parked();
    let first = cx.debug_bounds("reply-card-d1").expect("the first card");
    let second = cx.debug_bounds("reply-card-d2").expect("the second card");
    assert!(
        !first.intersects(&second),
        "{first:?} and {second:?} overlap"
    );
    for (card, at) in [(first, [0.8, 0.4]), (second, [0.45, 0.62])] {
        let pin = on_picture(&app, cx, at);
        assert!(!card.contains(&pin), "{card:?} covers the pin at {pin:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// C compares in the ask's way: swiped, with the line's grip; he may choose
/// fade, whose bar and Space set how far the other shows, or side by side.
#[gpui::test]
fn compare_opens_as_the_ask_says_and_he_can_switch(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![two_takes("AH3", Some("swipe"))]);
    let dir = scratch("compare");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    assert_eq!(app.read_with(cx, |a, _| a.compare_mode()), Compare::Swipe);
    app.update(cx, |a, cx| a.toggle_side(cx));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("compare-swipe").is_some(),
        "the line's grip"
    );
    assert_eq!(
        app.read_with(cx, |a, _| a.rooms.borrow().len()),
        1,
        "one panel, the other drawn over it"
    );
    // Dragging the line moves where the other begins.
    let grip = centre(cx, "compare-swipe");
    let left = grip - gpui::point(gpui::px(80.), gpui::px(0.));
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(left, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(left, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let split = app.read_with(cx, |a, _| a.view.split);
    assert!(split < 0.49, "the line moved left: {split}");

    click(cx, "compare-Fade");
    assert_eq!(app.read_with(cx, |a, _| a.compare_mode()), Compare::Fade);
    assert!(
        cx.debug_bounds("compare-fade-bar").is_some(),
        "the fade's bar"
    );
    let fade = app.read_with(cx, |a, _| a.view.fade);
    // The keyboard on the surface, as a click there leaves it.
    cx.update(|window, cx| {
        let focus = app.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    let flipped = app.read_with(cx, |a, _| a.view.fade);
    assert!(
        (flipped == 1. || flipped == 0.) && flipped != fade,
        "Space shows one wholly: {fade} to {flipped}"
    );

    click(cx, "compare-Side by side");
    assert_eq!(
        app.read_with(cx, |a, _| a.rooms.borrow().len()),
        2,
        "side by side, two panels"
    );
    assert!(cx.debug_bounds("compare-fade-bar").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// An ask that says nothing compares side by side, as before.
#[gpui::test]
fn an_ask_that_says_nothing_compares_side_by_side(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![two_takes("AH4", None)]);
    let dir = scratch("compare-side");
    let (app, cx) = open(&desk, &dir, cx);
    assert_eq!(app.read_with(cx, |a, _| a.compare_mode()), Compare::Side);
    let _ = std::fs::remove_dir_all(dir);
}

//! A right click on anything in the Desk opens what can be done to it, and
//! a mark's words are written where the mark is: beside it on the picture,
//! under the passage on the paper, never down in the answer.

mod support;

use ahjo_app_desk::menus::Target;
use ahjo_app_kit::popup::Spot;
use support::*;

/// "Note here" pins the spot clicked and opens its note beside the pin,
/// over the picture; what he types is the mark's, Enter closes it, and a
/// right click on the pin takes it away.
#[gpui::test]
fn a_note_is_written_beside_the_spot_right_clicked(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![picture_ask("AH1")]);
    let dir = scratch("right-note");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    let at = centre(cx, "stage");
    right_click(cx, at);
    until(cx, "the menu", |cx| {
        app.read_with(cx, |a, cx| a.context_open(cx))
    });
    click(cx, "menu-label-Note here");
    let marks = app.read_with(cx, |a, _| a.marks());
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].kind, "pin");
    let p = marks[0].points[0];
    assert!(
        (p[0] - 0.5).abs() < 0.02 && (p[1] - 0.5).abs() < 0.02,
        "pinned where he clicked: {p:?}"
    );
    // The card stands beside the pin, on the picture.
    let card = cx.debug_bounds("note-card").expect("the note card");
    let stage = cx.debug_bounds("stage").expect("the stage");
    assert!(
        stage.contains(&card.origin),
        "the card is on the picture: {card:?} in {stage:?}"
    );
    let ui = cx.update(|w, _| w.ui_scale());
    let pin = at.map(|v| v / ui);
    let gap = (card.origin.y - pin.y)
        .abs()
        .min((card.bottom() - pin.y).abs());
    assert!(
        gap < gpui::px(60.),
        "the card is beside the pin: {card:?} by {pin:?}"
    );
    cx.simulate_input("Too dark here");
    // A right click in the note's words is the words' own: Cut, Copy and
    // Paste, not what the picture under the card offers.
    let field = centre(cx, "note-field");
    right_click(cx, field);
    assert!(
        cx.debug_bounds("menu-label-Copy").is_some(),
        "the field's menu"
    );
    assert!(
        cx.debug_bounds("menu-label-Note here").is_none(),
        "not the picture's"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("note-card").is_some(),
        "Escape closes the menu only"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        app.read_with(cx, |a, _| a.marks()[0].text.clone()),
        "Too dark here"
    );
    assert!(cx.debug_bounds("note-card").is_none(), "Enter closes it");

    // A click on the pin opens its note again, where it is.
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("note-card").is_some(),
        "a click on the pin opens it"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("note-card").is_none(),
        "Escape puts it away"
    );

    right_click(cx, at);
    click(cx, "menu-label-Remove mark 1");
    assert!(
        app.read_with(cx, |a, _| a.marks().is_empty()),
        "the pin is gone"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A right click on the document chooses the sentence there and offers the
/// pens; the note is written under that passage and goes on it.
#[gpui::test]
fn a_right_click_on_a_passage_offers_the_pens(cx: &mut gpui::TestAppContext) {
    let text = "# Gates\n\nThe gate is fine. It **opens** the next step.\n";
    let desk = FakeDesk::start(vec![doc_ask("AH1", text)]);
    let dir = scratch("right-paper");
    let (app, cx) = open(&desk, &dir, cx);
    let tap = text.find("opens").unwrap();
    let at = centre(cx, "paper");
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.context_menu(Target::Paper(tap), Spot::point(at), cx)
        })
    });
    cx.run_until_parked();
    let sentence = text.find("It **").unwrap()..text.find("step.").unwrap() + 5;
    assert_eq!(
        app.read_with(cx, |a, _| a.grading.chosen.clone()),
        Some(sentence.clone())
    );
    click(cx, "menu-label-Note");
    cx.simulate_input("Which step?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let marks = app.read_with(cx, |a, _| a.marks());
    assert_eq!(marks.len(), 1);
    assert_eq!(
        (
            marks[0].kind.as_str(),
            marks[0].start,
            marks[0].end,
            marks[0].text.as_str()
        ),
        (
            "note",
            Some(sentence.start),
            Some(sentence.end),
            "Which step?"
        )
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A right click on a mark in the list opens its menu against that mark,
/// in the light of the ask's world, and what it does is done to that mark.
#[gpui::test]
fn the_mark_menu_acts_on_the_clicked_mark_in_its_worlds_light(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::in_world("Korpi", vec![picture_ask("AH1")]);
    let dir = scratch("right-mark");
    let (app, cx) = open(&desk, &dir, cx);
    until(cx, "the picture", |cx| {
        app.read_with(cx, |a, _| a.picture_shown())
    });
    let ui = cx.update(|w, _| w.ui_scale());
    let middle = centre(cx, "stage");
    for dx in [-30., 30.] {
        let at = gpui::point(middle.x + gpui::px(dx), middle.y);
        right_click(cx, at);
        click(cx, "menu-label-Note here");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    let marks = app.read_with(cx, |a, _| a.marks());
    assert_eq!(marks.len(), 2);
    let (first, second) = (marks[0].id.clone(), marks[1].id.clone());
    let row: &'static str = format!("answer-mark-{second}").leak();
    let mut drawn = None;
    until(cx, "the second mark listed", |cx| {
        drawn = cx.debug_bounds(row);
        drawn.is_some()
    });
    let drawn = drawn.unwrap();
    right_click(cx, drawn.center().map(|v| v * ui));
    let menu = cx.debug_bounds("popup").expect("its menu");
    assert!(
        (menu.top() - drawn.bottom()).abs() <= gpui::px(1.)
            && menu.left() < drawn.right()
            && menu.right() > drawn.left(),
        "{menu:?} hangs from the mark's row {drawn:?}"
    );
    let (light, now) = app.read_with(cx, |a, cx| {
        (
            a.world(0).unwrap().theme(&a.base).accent,
            ahjo_app_kit::theme::theme(cx).accent,
        )
    });
    assert_eq!(now, light, "the menu stands in the world's light");
    click(cx, "menu-label-Remove mark 2");
    let left: Vec<String> = app.read_with(cx, |a, _| a.marks().into_iter().map(|m| m.id).collect());
    assert_eq!(left, [first], "only the clicked mark went");
    let _ = std::fs::remove_dir_all(dir);
}

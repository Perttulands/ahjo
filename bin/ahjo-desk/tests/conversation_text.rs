//! The conversation's words are text he can take: a drag selects them, a
//! double press a word, Ctrl+C and the right-click menu copy them, and a
//! web address in them is a link. None of it chooses the card it is on.

mod support;

use ahjo_app_desk::app::DeskApp;
use ahjo_app_desk::menus::Target;
use ahjo_app_kit::popup::Spot;
use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    VisualTestContext,
};
use support::*;

/// Where `words` start and end in the conversation, in the platform's
/// pixels.
fn words_at(
    app: &Entity<DeskApp>,
    cx: &mut VisualTestContext,
    words: &str,
) -> (Point<Pixels>, Point<Pixels>) {
    cx.run_until_parked();
    let ui = cx.update(|window, _| window.ui_scale());
    let (a, b) = app
        .read_with(cx, |a, _| a.prose.borrow().where_is(words))
        .unwrap_or_else(|| panic!("{words:?} is drawn"));
    (a.map(|v| v * ui), b.map(|v| v * ui))
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, clicks: usize) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: clicks,
        first_mouse: false,
    });
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>, clicks: usize) {
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: clicks,
    });
    cx.run_until_parked();
}

/// The left button pressed at `from`, moved to `to` and let go there.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    press(cx, from, 1);
    let half = gpui::point((from.x + to.x) / 2., (from.y + to.y) / 2.);
    for at in [half, to] {
        cx.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        });
    }
    release(cx, to, 1);
}

fn picked(app: &Entity<DeskApp>, cx: &mut VisualTestContext) -> Option<usize> {
    app.read_with(cx, |a, _| a.draft().pick)
}

fn copied(app: &Entity<DeskApp>, cx: &mut VisualTestContext) -> Option<String> {
    app.read_with(cx, |a, _| a.prose.borrow().copied())
}

/// Words dragged over on an option's card are selected, not chosen, and
/// Ctrl+C copies them; a plain click on the same words still chooses it,
/// and a double press takes one word without choosing it again.
#[gpui::test]
fn words_selected_on_a_card_do_not_choose_it(cx: &mut gpui::TestAppContext) {
    let desk = FakeDesk::start(vec![picture_ask("AH1")]);
    let dir = scratch("select-card");
    let (app, cx) = open(&desk, &dir, cx);
    let (from, to) = words_at(&app, cx, "Quiet");
    drag(cx, from, to);
    assert_eq!(copied(&app, cx).as_deref(), Some("Quiet"));
    assert_eq!(picked(&app, cx), None, "a drag on the card chose it");
    cx.simulate_keystrokes("ctrl-c");
    cx.run_until_parked();
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some("Quiet"),
        "Ctrl+C copies the words selected"
    );

    cx.simulate_click(from, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(copied(&app, cx), None, "a click ends the selection");
    assert_eq!(picked(&app, cx), Some(0), "a plain click still chooses");

    // A double press on the other card's name: the first press is a
    // click and chooses it, the second takes the word and chooses nothing.
    let (ember, _) = words_at(&app, cx, "Ember");
    press(cx, ember, 1);
    release(cx, ember, 1);
    assert_eq!(picked(&app, cx), Some(1));
    press(cx, ember, 2);
    release(cx, ember, 2);
    assert_eq!(copied(&app, cx).as_deref(), Some("Ember"));
    assert_eq!(picked(&app, cx), Some(1), "the double press chose again");

    // The selection runs across the question and the cards, in reading
    // order.
    let (which, _) = words_at(&app, cx, "Which way?");
    let (_, warm) = words_at(&app, cx, "Warm");
    drag(cx, which, warm);
    assert_eq!(
        copied(&app, cx).as_deref(),
        Some("Which way?\n\nMoss\nQuiet\nthe agent would take this one.\n\nEmber\nWarm")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A web address in the question is a link: a click opens it in the
/// browser, and its right-click menu copies it. On a card a click on a
/// link opens it without choosing the card.
#[gpui::test]
fn a_web_address_in_the_words_is_a_link(cx: &mut gpui::TestAppContext) {
    let mut ask = picture_ask("AH1");
    ask["question"] = "Which way? The notes are at https://example.com/notes.".into();
    ask["options"][1]["why"] = "Warm, as https://example.com/ember shows".into();
    let desk = FakeDesk::start(vec![ask]);
    let dir = scratch("select-link");
    let (app, cx) = open(&desk, &dir, cx);

    let (link, _) = words_at(&app, cx, "example.com/notes");
    cx.simulate_click(link, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/notes"),
        "a click opens it, the sentence's last stop left out"
    );

    let ui = cx.update(|window, _| window.ui_scale());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.context_menu(
                Target::Words(String::new()),
                Spot::point(link.map(|v| v / ui)),
                cx,
            )
        })
    });
    cx.run_until_parked();
    click(cx, "menu-label-Copy link");
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some("https://example.com/notes")
    );

    let (on_card, _) = words_at(&app, cx, "example.com/ember");
    cx.simulate_click(on_card, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/ember")
    );
    assert_eq!(picked(&app, cx), None, "the link on the card chose it");
    let _ = std::fs::remove_dir_all(dir);
}

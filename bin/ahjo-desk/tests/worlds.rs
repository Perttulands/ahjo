//! Each project is a world (AH51): every desk's open asks stand in one
//! list, the newest first, each row in its project's world; the rail
//! shows one desk's asks alone, and the list can stand by project.

mod support;

use ahjo_app_desk::desk::Order;
use serde_json::Value;
use support::*;

fn at(mut ask: Value, created: &str) -> Value {
    ask["created_at"] = created.into();
    ask
}

fn ids(
    app: &gpui::Entity<ahjo_app_desk::app::DeskApp>,
    cx: &mut gpui::VisualTestContext,
) -> Vec<String> {
    app.read_with(cx, |a, _| a.listed().into_iter().map(|k| k.1).collect())
}

#[gpui::test]
fn every_desk_in_one_list_and_one_desk_alone_on_the_rail(cx: &mut gpui::TestAppContext) {
    let korpi = FakeDesk::in_world(
        "Korpi",
        vec![
            at(picture_ask("KQ1"), "2026-11-23T08:00:00+00:00"),
            at(picture_ask("KQ2"), "2026-11-23T10:00:00+00:00"),
        ],
    );
    let ahjo = FakeDesk::start(vec![at(picture_ask("AH1"), "2026-11-23T09:00:00+00:00")]);
    let dir = scratch("worlds");
    let (app, cx) = open_desks(&[("Korpi", &korpi), ("Ahjo", &ahjo)], &dir, cx);
    until(cx, "both desks", |cx| ids(&app, cx).len() == 3);
    assert_eq!(
        ids(&app, cx),
        ["KQ2", "AH1", "KQ1"],
        "the newest first, across desks"
    );

    // Korpi's world comes with its painting; a desk without one wears the
    // theme, and its type, not installed, leaves the theme's.
    until(cx, "Korpi's painting", |cx| {
        app.read_with(cx, |a, _| a.world(0).is_some_and(|w| w.painting.is_some()))
    });
    app.read_with(cx, |a, _| {
        assert!(a.world(1).is_none());
        assert!(a.world(0).unwrap().display.is_none());
    });
    assert!(
        cx.debug_bounds("world-band").is_some(),
        "KQ2 is in front, in its world"
    );

    click(cx, "rail-desk-1");
    assert_eq!(ids(&app, cx), ["AH1"], "Ahjo's asks alone");
    let front = app.read_with(cx, |a, _| a.current.clone().map(|k| k.1));
    assert_eq!(
        front.as_deref(),
        Some("AH1"),
        "the ask in front was not listed: the first is"
    );
    assert!(
        cx.debug_bounds("world-band").is_none(),
        "Ahjo declares no world"
    );
    click(cx, "rail-desk-1");
    assert_eq!(ids(&app, cx).len(), 3, "chosen again, every desk's");

    cx.simulate_keystrokes("alt-1");
    assert_eq!(ids(&app, cx), ["KQ2", "KQ1"]);
    cx.simulate_keystrokes("alt-0");
    assert_eq!(ids(&app, cx).len(), 3);

    app.update(cx, |a, cx| a.set_order(Order::ByProject, cx));
    cx.run_until_parked();
    assert_eq!(
        ids(&app, cx),
        ["KQ2", "KQ1", "AH1"],
        "each desk's together, the newest first"
    );
    assert!(cx.debug_bounds("group-0").is_some() && cx.debug_bounds("group-1").is_some());
    click(cx, "group-1");
    assert_eq!(
        ids(&app, cx),
        ["AH1"],
        "a project's head shows its asks alone"
    );
}

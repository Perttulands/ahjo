#![cfg(unix)]
mod common;
use ahjo_app_kit::link::client::LinkState;
use ahjo_node_kit::{Listing, NodeClient};
use ahjo_testkit::app::{Served, Started, serve, until};
use ahjo_testkit::{node::Node, sessions};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

const AREAS: &[Listing] = &[sessions::LISTING, ahjo_issue::LISTING, ahjo_relays::LISTING];
fn start() -> Served<()> {
    serve(move || async move {
        let node = Node::start(AREAS, "").await.unwrap();
        let folder = node.dir().join("relays/relays");
        std::fs::create_dir_all(&folder).unwrap();
        let original = include_str!("fixtures/solo-lab.relay.toml");
        let (prefix, rest) = original.split_once("[[step]]").unwrap();
        let (step, suffix) = rest.split_once("[[end]]").unwrap();
        let mut relay = prefix.to_owned();
        for n in 1..=5 {
            let step = step
                .replace("fmn_work", &format!("fmn_{n}"))
                .replace("seat_work", &format!("seat_{n}_opaque"))
                .replace("title = \"Work\"", &format!("title = \"Step {n}\""));
            relay.push_str("[[step]]");
            relay.push_str(&step);
        }
        relay.push_str("[[end]]");
        relay.push_str(&suffix.replace("fmn_work", "fmn_1"));
        relay = relay.replace("from = \"fmn_1:port_out\"", "from = \"fmn_5:port_out\"");
        for n in 1..4 {
            relay.push_str(&format!("\n[[wire]]\nid = \"edge_{n}\"\nfrom = \"fmn_{n}:port_out\"\nto = \"fmn_{}:port_in\"\n", n + 1));
        }
        std::fs::write(folder.join("hello.relay.toml"), relay).unwrap();
        Started::new(node, ())
    })
}
#[gpui::test]
fn five_step_canvas_can_pan_zoom_and_connect_visible_ports(cx: &mut TestAppContext) {
    let running = start();
    let settings = std::env::temp_dir()
        .join(format!("ahjo-five-canvas-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let url = running.url.clone();
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_relays_app::build],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    until(cx, "link", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    let click = |cx: &mut VisualTestContext, id: &str| {
        let id: &'static str = Box::leak(id.to_string().into_boxed_str());
        let at = cx.debug_bounds(id).expect(id).center();
        cx.simulate_click(at, Modifiers::none());
    };
    let relay = format!("relay-{}-hello", running.id);
    until(cx, "relay", |cx| {
        cx.debug_bounds(Box::leak(relay.clone().into_boxed_str()))
            .is_some()
    });
    click(cx, &relay);
    until(cx, "five step canvas", |cx| {
        cx.debug_bounds("relay-card-fmn_5").is_some()
    });
    click(cx, "canvas-fit");
    cx.run_until_parked();
    let bounds = cx.debug_bounds("relay-canvas").unwrap();
    for n in 1..=5 {
        let id = Box::leak(format!("relay-card-fmn_{n}").into_boxed_str());
        let card = cx.debug_bounds(id).unwrap();
        assert!(
            card.center().x >= bounds.origin.x
                && card.center().x < bounds.origin.x + bounds.size.width,
            "card {n}: {card:?}, canvas {bounds:?}"
        );
    }
    assert!(
        cx.debug_bounds("canvas-seat-Worker-Builder-Codex")
            .is_some()
    );
    assert!(
        cx.debug_bounds("canvas-seat-\"Worker\" (seat_1_opaque)-Builder-Codex")
            .is_none()
    );
    let before = cx.debug_bounds("relay-card-fmn_1").unwrap();
    let at = point(bounds.origin.x + px(8.), bounds.origin.y + px(20.));
    let moved = point(at.x + px(30.), at.y + px(15.));
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("relay-card-fmn_1").unwrap().origin.x > before.origin.x);
    click(cx, "canvas-fit");
    cx.run_until_parked();
    let before = cx.debug_bounds("relay-card-fmn_1").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: bounds.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-35.))),
        modifiers: Default::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    cx.run_until_parked();
    assert_ne!(
        cx.debug_bounds("relay-card-fmn_1").unwrap().origin.y,
        before.origin.y
    );
    click(cx, "canvas-fit");
    cx.run_until_parked();
    let from = cx
        .debug_bounds("relay-port-fmn_4:port_out")
        .unwrap()
        .center();
    let to = cx
        .debug_bounds("relay-port-fmn_5:port_in")
        .unwrap()
        .center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let client = NodeClient::new(Some(&format!("{}/", running.url))).unwrap();
    until(cx, "new step wire", |_| {
        rt.block_on(common::call(
            &client,
            "relay_show",
            serde_json::json!({"relay":"hello","full":true}),
        ))
        .unwrap()["relay"]["wire"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["from"] == "fmn_4:port_out" && c["to"] == "fmn_5:port_in")
    });
}

/// A board too long to read whole opens readable on its start rather than
/// fitted tiny; Fit shows it whole, and Ctrl+0 goes back to how it opened.
#[gpui::test]
fn a_long_board_opens_readable_at_its_start(cx: &mut TestAppContext) {
    let running = start();
    let settings = std::env::temp_dir()
        .join(format!("ahjo-open-canvas-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let url = running.url.clone();
    let (shell, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_relays_app::build],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    // Low enough that five steps cannot all be read at once, wrapped or not
    // (a step card is 62 high, so it takes much less than it once did).
    cx.simulate_resize(gpui::size(px(1280.), px(300.)));
    until(cx, "link", |cx| {
        shell.read_with(cx, |s, cx| {
            s.hub().read(cx).fleet.here().state == LinkState::Open
        })
    });
    let bounds = |cx: &mut VisualTestContext, id: &str| {
        cx.debug_bounds(Box::leak(id.to_string().into_boxed_str()))
    };
    let click = |cx: &mut VisualTestContext, id: &str| {
        let at = bounds(cx, id).expect(id).center();
        cx.simulate_click(at, Modifiers::none());
    };
    let relay = format!("relay-{}-hello", running.id);
    until(cx, "relay", |cx| bounds(cx, &relay).is_some());
    click(cx, &relay);
    until(cx, "board", |cx| bounds(cx, "relay-card-fmn_1").is_some());
    let canvas = bounds(cx, "relay-canvas").unwrap();
    // Shown when it lies wholly on the board: a board laid out for its
    // room wraps into rows, so the end may be further down rather than on.
    let (right, bottom) = (
        canvas.origin.x + canvas.size.width,
        canvas.origin.y + canvas.size.height,
    );
    let shown = |cx: &mut VisualTestContext, id: &str| {
        bounds(cx, id).is_some_and(|card| {
            card.origin.x + card.size.width <= right && card.origin.y + card.size.height <= bottom
        })
    };
    let opened = bounds(cx, "relay-card-fmn_1").unwrap().size.width;
    assert!(shown(cx, "relay-card-fmn_1"), "the start is in view");
    assert!(!shown(cx, "relay-card-fmn_5"), "the end is further on");
    click(cx, "canvas-fit");
    cx.run_until_parked();
    assert!(shown(cx, "relay-card-fmn_5"), "Fit shows it whole");
    assert!(bounds(cx, "relay-card-fmn_1").unwrap().size.width < opened);
    click(cx, "relay-card-fmn_1");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("ctrl-0");
    cx.run_until_parked();
    assert_eq!(
        bounds(cx, "relay-card-fmn_1").unwrap().size.width,
        opened,
        "Ctrl+0 opens it as it opened"
    );
    assert!(!shown(cx, "relay-card-fmn_5"));
}

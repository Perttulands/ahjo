#![cfg(unix)]
use ahjo_node_kit::Listing;
use ahjo_testkit::app::{Served, Started, click, serve, until};
use ahjo_testkit::{node::Node, sessions};
use gpui::{TestAppContext, VisualTestContext};
use std::path::PathBuf;
const AREAS: &[Listing] = &[sessions::LISTING, ahjo_issue::LISTING, ahjo_relays::LISTING];
struct Fixture {
    bad: PathBuf,
}
fn start() -> Served<Fixture> {
    serve(move || async move {
        let node = Node::start(AREAS, "").await.unwrap();
        let root = node.dir().join("relays");
        std::fs::create_dir_all(root.join("relays")).unwrap();
        std::fs::create_dir_all(root.join("comments")).unwrap();
        std::fs::write(
            root.join("relays/hello.relay.toml"),
            include_str!("fixtures/solo-lab.relay.toml"),
        )
        .unwrap();
        let bad = root.join("comments/hello.comments.toml");
        std::fs::write(&bad, "invalid = [").unwrap();
        Started::new(node, Fixture { bad })
    })
}
fn has(cx: &mut VisualTestContext, id: &str) -> bool {
    cx.debug_bounds(Box::leak(id.to_owned().into_boxed_str()))
        .is_some()
}
#[gpui::test]
fn failed_comments_read_can_be_retried(cx: &mut TestAppContext) {
    let running = start();
    let settings = std::env::temp_dir()
        .join(format!("ahjo-reply-retry-{}", std::process::id()))
        .join("app.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let url = running.url.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        ahjo_app_shell::start(
            &[ahjo_relays_app::build],
            Some(url),
            Some(settings),
            window,
            cx,
        )
    });
    let relay = format!("relay-{}-hello", running.id);
    until(cx, "relay", |cx| has(cx, &relay));
    click(cx, &relay);
    until(cx, "comments read failure", |cx| {
        has(cx, "canvas-comments-error") && has(cx, "canvas-comments-retry")
    });
    std::fs::remove_file(&running.bad).unwrap();
    click(cx, "canvas-comments-retry");
    until(cx, "comments recovered", |cx| {
        !has(cx, "canvas-comments-error") && has(cx, "canvas-comment-pin-fmn_work")
    });
}

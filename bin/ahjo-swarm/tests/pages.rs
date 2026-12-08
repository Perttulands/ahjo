//! The app's real list of pages mounts together: no two share an id, a
//! frame kind, an `everywhere` chord or a setting key, and none takes a kind
//! the link or the shell owns; its chords keep the key map. The hub never
//! dials a node.

use ahjo_app_kit::Hub;
use ahjo_app_kit::link::socket::Net;
use ahjo_app_shell::shell::mount;
use gpui::{AppContext, TestAppContext};

#[gpui::test]
fn the_listed_pages_mount_together(cx: &mut TestAppContext) {
    cx.update(ahjo_app_shell::prepare);
    let cx = cx.add_empty_window();
    let (tx, _rx) = async_channel::unbounded();
    let mounted = cx.update(|window, cx| {
        let hub = cx.new(|cx| Hub::new(Net::start(), tx, None, cx));
        mount(ahjo_app_swarm::PAGES, &hub, window, cx).map(|pages| (pages.len(), pages[0].meta.id))
    });
    // Each listed page, and the shell's Settings page.
    assert_eq!(
        mounted.unwrap(),
        (ahjo_app_swarm::PAGES.len() + 1, "sessions")
    );
}

/// Swarm had a Brain tab; Ahjo Brain is its own app now, and Swarm keeps
/// only the Brain panel (Ctrl+Shift+B). A settings file the tab wrote to still
/// opens, keeps what it holds, and shows no Brain tab.
#[gpui::test]
fn a_settings_file_from_the_brain_tab_still_opens(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("ahjo-swarm-brain-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.json");
    std::fs::write(&path, r#"{"theme": "nord", "brain": {"read": 18}}"#).unwrap();
    cx.update(ahjo_app_shell::prepare);
    let cx = cx.add_empty_window();
    let (tx, _rx) = async_channel::unbounded();
    let settings = path.clone();
    let (tabs, theme, brain) = cx.update(|window, cx| {
        let hub = cx.new(|cx| Hub::new(Net::start(), tx, Some(settings), cx));
        let pages = mount(ahjo_app_swarm::PAGES, &hub, window, cx).unwrap();
        let settings = &hub.read(cx).settings;
        (
            pages
                .iter()
                .filter(|p| p.meta.tab)
                .map(|p| p.meta.id)
                .collect::<Vec<_>>(),
            settings.theme.clone(),
            settings.sections.get("brain").cloned(),
        )
    });
    assert_eq!(theme, "nord", "the file was read");
    assert_eq!(brain, Some(serde_json::json!({"read": 18})), "and kept");
    assert!(!path.with_extension("json.broken").exists());
    assert!(!tabs.contains(&"brain"), "there is no Brain tab: {tabs:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The key map chosen on the desk (AH63), held on the real pages: every
/// chord is Ctrl+Shift and a letter or Ctrl with a digit, Tab, a function
/// key or `,`; every Alt key and every plain Ctrl letter is the program's,
/// on every page.
#[gpui::test]
fn every_alt_key_and_plain_ctrl_letter_is_the_programs(cx: &mut TestAppContext) {
    use ahjo_app_kit::chords::{KeyLike, Keyboard, Verdict, route};
    // The shell's pages ask the hub, whose link runs on its own thread.
    cx.executor().allow_parking();
    cx.update(ahjo_app_shell::prepare);
    let (tx, _rx) = async_channel::unbounded();
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let hub = cx.new(|cx| Hub::new(Net::start(), tx, None, cx));
        let pages = mount(ahjo_app_swarm::PAGES, &hub, window, cx).unwrap();
        ahjo_app_shell::Shell::new(hub, pages, window, cx)
    });
    cx.run_until_parked();
    let on = Keyboard {
        on: true,
        surfaces: false,
        kept: false,
    };
    let key = |key: &str, ctrl, alt, shift| KeyLike {
        key: key.into(),
        ch: Some(key.into()),
        ctrl,
        alt,
        shift,
        ..Default::default()
    };
    let label = |all: &[ahjo_app_kit::chords::Chord], k: KeyLike| match route(&k, &on, all) {
        Verdict::Direct(row) => Some(row.label),
        _ => None,
    };
    // Each listed page, and the shell's Settings page.
    let pages = ahjo_app_swarm::PAGES.len() + 1;
    let letters: Vec<String> = ('a'..='z').map(String::from).collect();
    let others = [
        "1", "2", "9", "+", "-", "tab", "enter", "space", "left", "f1",
    ];
    for i in 0..pages {
        let all = shell.update_in(cx, |s, window, cx| {
            s.show(i, window, cx);
            s.chords(cx)
        });
        let page = shell.read_with(cx, |s, _| s.shown_page());
        for k in letters.iter().map(String::as_str).chain(others) {
            for shift in [false, true] {
                assert_eq!(
                    label(&all, key(k, false, true, shift)),
                    None,
                    "{page:?}: Alt+{k}"
                );
                // AltGr: Ctrl+Alt on Windows.
                assert_eq!(
                    label(&all, key(k, true, true, shift)),
                    None,
                    "{page:?}: AltGr+{k}"
                );
            }
        }
        for k in &letters {
            assert_eq!(
                label(&all, key(k, true, false, false)),
                None,
                "{page:?}: Ctrl+{k}"
            );
        }
    }
    // The map, from the Sessions page.
    let all = shell.update_in(cx, |s, window, cx| {
        s.show(0, window, cx);
        s.chords(cx)
    });
    for (k, shift, want) in [
        ("m", true, "Overview of every session"),
        ("j", true, "Issues beside, or put the item beside away"),
        ("i", true, "Files panel"),
        ("b", true, "Brain panel"),
        ("enter", true, "Send from the focused session"),
        ("space", true, "Go to the session that asks or reported"),
        ("n", true, "Launcher in the focused window"),
        ("s", true, "Sessions panel"),
        ("e", true, "Menu of the focused window"),
        ("p", true, "Find a session by name; Enter peeks the match"),
        ("f", true, "Find text in every session's output"),
        ("o", true, "Find a file and open it"),
        ("f12", true, "Report an issue"),
        ("u", true, "Plugin panel"),
        ("k", true, "Every shortcut"),
        ("+", true, "Add a window"),
        ("-", true, "Remove the last empty window"),
        ("1", false, "Sessions tab 1"),
        ("tab", false, "Next window"),
        ("tab", true, "Previous window"),
        ("f1", false, "Show Sessions"),
        ("f2", false, "Show Files"),
        ("f3", false, "Show Harness"),
        ("f4", false, "Show Issues"),
        ("f5", false, "Show Relays"),
        ("f6", false, "Show Operations"),
        ("f7", false, "Show Host"),
        ("f8", false, "Show Settings"),
        (",", false, "Show Settings"),
    ] {
        assert_eq!(
            label(&all, key(k, true, false, shift)).as_deref(),
            Some(want),
            "Ctrl{}+{k}",
            if shift { "+Shift" } else { "" }
        );
    }
}

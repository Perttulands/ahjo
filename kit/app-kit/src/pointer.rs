//! What the pointer pressed and what open popups came from, so a thing's
//! tooltip never covers what it opened (every
//! [`crate::widgets::kit::button`] reports its press here; the frame says
//! what each popup it draws came from).

use gpui::{
    App, Bounds, DispatchPhase, Global, HitboxBehavior, MouseButton, MouseDownEvent, Pixels,
    Window, WindowId, canvas, div, prelude::*,
};
use std::collections::HashMap;

/// The button last pressed, while the pointer has not left it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pressed {
    pub bounds: Option<Bounds<Pixels>>,
}

impl Global for Pressed {}

/// The bounds of the button last pressed, while the pointer is still on it.
pub fn pressed(cx: &App) -> Option<Bounds<Pixels>> {
    cx.try_global::<Pressed>().and_then(|p| p.bounds)
}

/// The things the popups open in each window came from, as last drawn.
#[derive(Default)]
struct Opened(HashMap<WindowId, Vec<Bounds<Pixels>>>);

impl Global for Opened {}

/// The frame drew `window`'s popups, opened from `things`.
pub fn opened_from(window: &Window, things: Vec<Bounds<Pixels>>, cx: &mut App) {
    let id = window.window_handle().window_id();
    let opened = &mut cx.default_global::<Opened>().0;
    if things.is_empty() {
        opened.remove(&id);
    } else {
        opened.insert(id, things);
    }
}

/// Whether a tooltip shown now would cover what its thing opened: the
/// pointer is on a thing an open popup came from, or pressed a button and
/// has not left it since. A pressed button the pointer has left is
/// forgotten here.
pub fn quiet(window: &Window, cx: &mut App) -> bool {
    let here = window.mouse_position();
    let over_opened = cx
        .try_global::<Opened>()
        .and_then(|o| o.0.get(&window.window_handle().window_id()))
        .is_some_and(|things| things.iter().any(|b| b.contains(&here)));
    if over_opened {
        return true;
    }
    match pressed(cx) {
        Some(b) if b.contains(&window.mouse_position()) => true,
        Some(_) => {
            cx.set_global(Pressed::default());
            false
        }
        None => false,
    }
}

/// An empty element inside a button, as large as it, that notes a press on
/// it and forgets it once the pointer has left.
pub fn watch() -> impl IntoElement {
    div().absolute().inset_0().child(
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            |bounds, hitbox, window, cx| {
                if pressed(cx) == Some(bounds) && !bounds.contains(&window.mouse_position()) {
                    cx.set_global(Pressed::default());
                }
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        cx.set_global(Pressed {
                            bounds: Some(bounds),
                        });
                    }
                });
            },
        )
        .size_full(),
    )
}

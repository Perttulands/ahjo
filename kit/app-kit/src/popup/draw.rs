//! How an open popup is drawn: beside its spot ([`super::beside`]), in
//! the shell's frame with its close control, never larger than the window,
//! over a cover that takes every press outside it. What a press outside or
//! the close control does is the stack's ([`crate::frame::ask_close`]); the
//! content (a page's view, or a menu's rows) comes drawn.

use super::{Open, Outside};
use crate::theme::{motion, size, theme};
use crate::widgets::{kit, pane};
use gpui::{
    Animation, AnimationExt, AnyElement, App, IntoElement, MouseButton, Window, deferred, div,
    ease_out_quint, prelude::*, px,
};
use std::rc::Rc;
use std::time::Duration;

/// The room between a close control and its frame's corner.
pub(crate) const CLOSE_INSET: f32 = 2.;

/// What closing from the popup itself does: a press outside it (when it
/// closes on one) or on its close control.
pub(crate) type AskClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// `open` drawn over everything at `priority`, showing `content`, with
/// `record` (what keeps where it was drawn) filling its frame.
pub(crate) fn draw(
    open: &Open,
    content: AnyElement,
    record: impl IntoElement,
    ask_close: AskClose,
    priority: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let id = open.id();
    let viewport = window.viewport_size();
    let t = theme(cx).clone();
    let close = {
        let ask = ask_close.clone();
        kit::close(&t, "popup-close", None)
            .m(px(CLOSE_INSET))
            .on_click(move |_, window, cx| ask(window, cx))
    };
    let mut cover = div().absolute().inset_0().occlude();
    if open.popup.outside == Outside::Close {
        for button in [MouseButton::Left, MouseButton::Right] {
            let ask = ask_close.clone();
            cover = cover.on_mouse_down(button, move |_, window, cx| ask(window, cx));
        }
    }
    deferred(
        cover.child(
            super::beside(open.popup.spot, viewport).child(
                // The shell's frame, its content and its close control
                // at the top right, where it stays as the content scrolls.
                kit::panel(&t)
                    .relative()
                    .child(record)
                    .id(id.element("popup-frame"))
                    .debug_selector(|| "popup".into())
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .flex()
                    .items_start()
                    .child(
                        pane::scroll(id.element("popup"))
                            // Never larger than the window it is kept
                            // inside: a drawn popup gives way to it
                            // ([`super::form`] keeps its actions in
                            // view), and anything else taller scrolls
                            // there.
                            .max_w(
                                viewport.width
                                    - px(2. * size::POPUP_EDGE + size::CLOSE + 2. * CLOSE_INSET),
                            )
                            .max_h(viewport.height - px(2. * size::POPUP_EDGE))
                            .child(content),
                    )
                    .child(close)
                    .with_animation(
                        id.element("popup-in"),
                        Animation::new(Duration::from_millis(motion::PANEL_IN))
                            .with_easing(ease_out_quint()),
                        // A fade only: it stands where it will stay from
                        // its first frame.
                        |d, x| d.opacity(x),
                    ),
            ),
        ),
    )
    .with_priority(priority)
    .into_any_element()
}

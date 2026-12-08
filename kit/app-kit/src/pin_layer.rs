//! The pin layer (ADR 0008): a frozen picture of the screen in a window
//! of its own laid over it, where the user points at what a report is
//! about. A click drops a pin on a spot, a drag marks an area, a pin drags
//! to move and a right click takes it away. Before the first pin, the
//! window under the pointer shows its outline and the project it would go
//! to. The owner's report box stands beside the first pin, on the side
//! where it covers no pin, and keeps the keyboard. Escape leaves.
//!
//! The owner opens it with the picture taken before anything drew
//! ([`open`]), gives it the report box ([`PinLayer::set_report`]), reads
//! the marks as they change ([`PinLayerEvent::Marked`], [`PinLayer::marks`])
//! and closes it once the report is filed ([`close`]).

use crate::capture::Picture;
use crate::theme::{Theme, perched, size, theme};
use ahjo_core::Error;
use gpui::{
    AnyView, App, AppContext, Bounds, BoxShadow, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Image, ImageFormat, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, Render, SharedString, Size, Window,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, img, point, prelude::*, px,
    size as sz,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// A pin's ring across, and the line it is drawn with.
const RING: f32 = 64.;
/// A pin's number: its badge's height.
const NUMBER: f32 = 20.;
/// The raven beside the first pin.
const RAVEN: f32 = 84.;
/// The report box's room from its pin, and from an area.
const BOX_GAP_SPOT: f32 = 56.;
const BOX_GAP_AREA: f32 = 24.;
/// The least room kept from the screen's edges.
const EDGE: f32 = 10.;
/// How far a press moves before it marks an area rather than a spot.
const AREA_LEAST: f32 = 14.;
/// The held screen goes this much towards the ground.
const VEIL: f32 = 0.3;
/// The light at the screen's edge: its line and its glow.
const EDGE_LINE: f32 = 2.;
const EDGE_GLOW: f32 = 160.;
/// The report box's height before it has been measured.
const BOX_TALL_GUESS: f32 = 300.;

/// A window on the frozen screen, where it stood, in the layer's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub bounds: Bounds<Pixels>,
    /// Its title, as its program gave it.
    pub title: SharedString,
    /// The program it belongs to, by its file's name; empty when unknown.
    pub program: SharedString,
    /// The project a report on it would go to, when one is known.
    pub project: Option<SharedString>,
}

/// What a pin marks, in the layer's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Spot(Point<Pixels>),
    Area(Bounds<Pixels>),
}

impl Mark {
    /// Its middle: where a spot is, or an area's centre.
    pub fn centre(&self) -> Point<Pixels> {
        match self {
            Mark::Spot(at) => *at,
            Mark::Area(b) => b.center(),
        }
    }

    /// Its bounds; a spot's is its ring's.
    fn bounds(&self) -> Bounds<Pixels> {
        match self {
            Mark::Spot(at) => Bounds::new(
                point(at.x - px(RING / 2.), at.y - px(RING / 2.)),
                sz(px(RING), px(RING)),
            ),
            Mark::Area(b) => *b,
        }
    }

    fn moved(self, by: Point<Pixels>) -> Mark {
        match self {
            Mark::Spot(at) => Mark::Spot(at + by),
            Mark::Area(b) => Mark::Area(Bounds::new(b.origin + by, b.size)),
        }
    }

    /// The mark in the picture's own pixels, for a picture `scale` times
    /// the layer's size: `(x, y, width, height)`, a spot's size zero.
    pub fn in_picture(&self, scale: f32) -> (u32, u32, u32, u32) {
        let at = |v: Pixels| (f32::from(v) * scale).max(0.).round() as u32;
        match self {
            Mark::Spot(p) => (at(p.x), at(p.y), 0, 0),
            Mark::Area(b) => (
                at(b.origin.x),
                at(b.origin.y),
                at(b.size.width),
                at(b.size.height),
            ),
        }
    }
}

/// What the layer tells its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum PinLayerEvent {
    /// A pin was dropped, moved or taken away.
    Marked,
    /// The user left with Escape; the layer has closed.
    Left,
}

/// What a press held down is doing.
#[derive(Clone, Copy)]
enum Press {
    /// Pressed on the picture: a spot when let go where it was, else an
    /// area from here.
    Pointing(Point<Pixels>),
    /// Moving pin `index`, which stood at `was` when pressed at `from`.
    Moving {
        index: usize,
        from: Point<Pixels>,
        was: Mark,
    },
}

pub struct PinLayer {
    picture: Arc<Image>,
    /// The picture's pixels for each of the layer's.
    scale: f32,
    windows: Vec<Shown>,
    marks: Vec<Mark>,
    pointer: Option<Point<Pixels>>,
    press: Option<Press>,
    report: Option<AnyView>,
    report_focus: Option<FocusHandle>,
    /// The report box's size as last drawn.
    report_size: Rc<Cell<Option<Size<Pixels>>>>,
    focus: FocusHandle,
    raven: Arc<Image>,
    /// Its own window, which [`close`] removes.
    window: Option<gpui::AnyWindowHandle>,
}

impl EventEmitter<PinLayerEvent> for PinLayer {}

impl Focusable for PinLayer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Opens the layer over `bounds` (the screen's, or a window's), showing
/// `picture`, which was taken of what is there before anything drew.
/// `windows` are the windows on it, the front one first.
pub fn open(
    bounds: Bounds<Pixels>,
    picture: &Picture,
    windows: Vec<Shown>,
    cx: &mut App,
) -> Result<Entity<PinLayer>, Error> {
    let png = picture.png()?;
    let scale = picture.width as f32 / f32::from(bounds.size.width).max(1.);
    let raven = perched(theme(cx));
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("ahjo-report".into()),
            ..Default::default()
        },
        move |window, cx| {
            let layer = cx.new(|cx| PinLayer {
                picture: Arc::new(Image::from_bytes(ImageFormat::Png, png)),
                scale,
                windows,
                marks: Vec::new(),
                pointer: None,
                press: None,
                report: None,
                report_focus: None,
                report_size: Rc::new(Cell::new(None)),
                focus: cx.focus_handle(),
                raven,
                window: Some(window.window_handle()),
            });
            let focus = layer.read(cx).focus.clone();
            window.focus(&focus, cx);
            layer
        },
    )
    .and_then(|handle: WindowHandle<PinLayer>| handle.entity(cx))
    .map_err(|e| Error::new("pin_layer_failed", e.to_string()))
}

/// Closes the layer, as filing does, once its window has finished what
/// it is doing (filing is heard while its report box handles a key). A
/// layer already gone is left so.
pub fn close(layer: &Entity<PinLayer>, cx: &mut App) {
    let Some(window) = layer.update(cx, |l, _| l.window.take()) else {
        return;
    };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    });
}

impl PinLayer {
    /// The report box, shown beside the first pin; `focus` is its text,
    /// where the keyboard goes back after every pin.
    pub fn set_report(&mut self, view: AnyView, focus: FocusHandle, cx: &mut Context<Self>) {
        self.report = Some(view);
        self.report_focus = Some(focus);
        cx.notify();
    }

    /// The pins, in the order they were dropped.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The picture's pixels for each of the layer's: a mark's
    /// [`Mark::in_picture`] takes it.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The windows the pins stand on, the front one first, each once.
    pub fn windows_marked(&self) -> Vec<Shown> {
        let mut out: Vec<Shown> = Vec::new();
        for mark in &self.marks {
            if let Some(w) = self.window_at(mark.centre())
                && !out.contains(w)
            {
                out.push(w.clone());
            }
        }
        out
    }

    /// The window on the screen at `at`, the front one where they overlap.
    pub fn window_at(&self, at: Point<Pixels>) -> Option<&Shown> {
        self.windows.iter().find(|w| w.bounds.contains(&at))
    }

    fn mark(&mut self, mark: Mark, window: &mut Window, cx: &mut Context<Self>) {
        self.marks.push(mark);
        self.marked(window, cx);
    }

    /// After any change to the pins: the owner hears, and the keyboard
    /// goes back to the report's text.
    fn marked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PinLayerEvent::Marked);
        if let Some(focus) = &self.report_focus {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window = None;
        cx.emit(PinLayerEvent::Left);
        window.remove_window();
    }

    fn pressed(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.press = Some(Press::Pointing(e.position));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn moved_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.pointer = Some(at);
        if let Some(Press::Moving { index, from, was }) = self.press
            && let Some(mark) = self.marks.get_mut(index)
        {
            *mark = was.moved(at - from);
        }
        cx.notify();
    }

    fn released(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match self.press.take() {
            Some(Press::Pointing(from)) => {
                let (dx, dy) = (f32::from(at.x - from.x), f32::from(at.y - from.y));
                let mark = if dx.abs() > AREA_LEAST && dy.abs() > AREA_LEAST {
                    Mark::Area(Bounds::from_corners(
                        point(from.x.min(at.x), from.y.min(at.y)),
                        point(from.x.max(at.x), from.y.max(at.y)),
                    ))
                } else {
                    Mark::Spot(from)
                };
                self.mark(mark, window, cx);
            }
            Some(Press::Moving { .. }) => self.marked(window, cx),
            None => {}
        }
    }

    fn take_away(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.marks.len() {
            self.marks.remove(index);
            if self.marks.is_empty() {
                window.focus(&self.focus, cx);
            }
            self.marked(window, cx);
        }
    }

    /// Where the report box stands: beside the first pin, on the side
    /// where it covers the fewest pins and stays on the screen.
    fn report_at(&self, screen: Size<Pixels>) -> Option<Point<Pixels>> {
        let first = self.marks.first()?.bounds();
        let size = self
            .report_size
            .get()
            .unwrap_or(sz(px(crate::theme::size::MENU * 2.), px(BOX_TALL_GUESS)));
        let gap = px(match self.marks[0] {
            Mark::Spot(_) => BOX_GAP_SPOT - RING / 2.,
            Mark::Area(_) => BOX_GAP_AREA,
        });
        let edge = px(EDGE);
        let fit_x = |x: Pixels| x.clamp(edge, (screen.width - size.width - edge).max(edge));
        let fit_y = |y: Pixels| y.clamp(edge, (screen.height - size.height - edge).max(edge));
        let beside_y = fit_y(first.origin.y - px(BOX_GAP_SPOT));
        let under_x = fit_x(first.center().x - size.width / 2.);
        let spots = [
            point(first.right() + gap, beside_y),
            point(first.left() - gap - size.width, beside_y),
            point(under_x, first.bottom() + gap),
            point(under_x, first.top() - gap - size.height),
        ];
        let on_screen = |p: &Point<Pixels>| {
            p.x >= edge
                && p.y >= edge
                && p.x + size.width <= screen.width - edge
                && p.y + size.height <= screen.height - edge
        };
        let covers = |p: &Point<Pixels>| {
            let room = Bounds::new(*p, size).dilate(px(RING / 2.));
            self.marks
                .iter()
                .filter(|m| room.intersects(&m.bounds()))
                .count()
        };
        spots
            .iter()
            .filter(|p| on_screen(p))
            .min_by_key(|p| covers(p))
            .copied()
            .or(Some(point(fit_x(spots[0].x), beside_y)))
    }
}

/// The ring, number and raven of pin `index`.
fn pin(
    t: &Theme,
    index: usize,
    mark: Mark,
    raven: Option<Arc<Image>>,
    cx: &mut Context<PinLayer>,
) -> gpui::AnyElement {
    let b = mark.bounds();
    let glow = BoxShadow {
        color: t.accent.opacity(0.55),
        offset: point(px(0.), px(0.)),
        blur_radius: px(18.),
        spread_radius: px(0.),
        inset: false,
    };
    let halo = BoxShadow {
        color: t.bg.opacity(0.6),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    };
    let ring = div()
        .id(("pin", index))
        .debug_selector(move || format!("pin-{index}"))
        .absolute()
        .left(b.origin.x)
        .top(b.origin.y)
        .w(b.size.width)
        .h(b.size.height)
        .border_2()
        .border_color(t.accent)
        .shadow(vec![halo, glow])
        .cursor_grab()
        .occlude()
        .map(|d| match mark {
            Mark::Spot(_) => d.rounded_full(),
            Mark::Area(_) => d.rounded(px(size::RADIUS)),
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |layer, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(was) = layer.marks.get(index).copied() {
                    layer.press = Some(Press::Moving {
                        index,
                        from: e.position,
                        was,
                    });
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |layer, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                layer.take_away(index, window, cx);
            }),
        );
    let number_at = match mark {
        Mark::Spot(_) => point(b.right() - px(NUMBER / 2.), b.top() - px(NUMBER / 2.)),
        Mark::Area(_) => point(b.left() - px(NUMBER / 2.), b.top() - px(NUMBER / 2.)),
    };
    let number = div()
        .absolute()
        .left(number_at.x)
        .top(number_at.y)
        .h(px(NUMBER))
        .min_w(px(NUMBER))
        .px(px(6.))
        .rounded_full()
        .bg(t.accent)
        .text_color(t.bg)
        .text_size(px(size::SMALL))
        .font_weight(gpui::FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child((index + 1).to_string());
    // Perched up and to the left of the pin, or under it near the top
    // edge, never over what it marks.
    let raven = raven.map(|raven| {
        let (x, y) = if b.top() < px(RAVEN + EDGE) {
            (b.left(), b.bottom() + px(EDGE))
        } else if b.left() < px(RAVEN + EDGE) {
            (b.right(), b.top() - px(RAVEN))
        } else {
            (
                b.left() - px(RAVEN) + px(EDGE),
                b.top() - px(RAVEN) + px(EDGE),
            )
        };
        img(raven)
            .debug_selector(|| "pin-raven".into())
            .absolute()
            .left(x)
            .top(y)
            .size(px(RAVEN))
    });
    div()
        .child(ring)
        .child(number)
        .when_some(raven, |d, r| d.child(r))
        .into_any_element()
}

impl Render for PinLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let screen = window.viewport_size();
        let me = cx.entity();
        let edge_light = vec![
            BoxShadow {
                color: t.accent.opacity(0.55),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(EDGE_LINE),
                inset: true,
            },
            BoxShadow {
                color: t.accent.opacity(0.16),
                offset: point(px(0.), px(0.)),
                blur_radius: px(EDGE_GLOW),
                spread_radius: px(0.),
                inset: true,
            },
        ];
        // Before the first pin: the window under the pointer, and where
        // a report on it would go.
        let outline = self
            .pointer
            .filter(|_| self.marks.is_empty())
            .and_then(|at| self.window_at(at))
            .map(|w| {
                let b = w.bounds;
                let named = match &w.project {
                    Some(project) => format!("{}  →  {project}", w.title),
                    None => w.title.to_string(),
                };
                div()
                    .debug_selector(|| "pin-outline".into())
                    .absolute()
                    .left(b.origin.x - px(4.))
                    .top(b.origin.y - px(4.))
                    .w(b.size.width + px(8.))
                    .h(b.size.height + px(8.))
                    .border_2()
                    .border_color(t.accent)
                    .rounded(px(size::RADIUS_PANEL))
                    .child(
                        div()
                            .absolute()
                            .left(px(-2.))
                            .top(px(-30.))
                            .px(px(9.))
                            .py(px(5.))
                            .rounded(px(size::RADIUS))
                            .bg(t.accent)
                            .text_color(t.bg)
                            .text_size(px(size::SMALL))
                            .font_weight(gpui::FontWeight::BOLD)
                            .whitespace_nowrap()
                            .child(named),
                    )
            });
        let hint = self.marks.is_empty().then(|| {
            div()
                .debug_selector(|| "pin-hint".into())
                .absolute()
                .top(px(18.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(14.))
                        .py(px(7.))
                        .rounded_full()
                        .bg(t.surface.opacity(0.92))
                        .border_1()
                        .border_color(t.divider)
                        .text_color(t.text2)
                        .text_size(px(size::NOTE))
                        .child("click the spot · drag an area · Esc back to work"),
                )
        });
        let area = match (self.press, self.pointer) {
            (Some(Press::Pointing(from)), Some(at)) => {
                let b = Bounds::from_corners(
                    point(from.x.min(at.x), from.y.min(at.y)),
                    point(from.x.max(at.x), from.y.max(at.y)),
                );
                Some(
                    div()
                        .absolute()
                        .left(b.origin.x)
                        .top(b.origin.y)
                        .w(b.size.width)
                        .h(b.size.height)
                        .border_2()
                        .border_color(t.accent)
                        .bg(t.accent.opacity(0.1))
                        .rounded(px(size::RADIUS)),
                )
            }
            _ => None,
        };
        let pins: Vec<_> = self
            .marks
            .clone()
            .into_iter()
            .enumerate()
            .map(|(i, m)| pin(&t, i, m, (i == 0).then(|| self.raven.clone()), cx))
            .collect();
        let report = self
            .report
            .clone()
            .zip(self.report_at(screen))
            .map(|(view, at)| {
                let measured = self.report_size.clone();
                crate::widgets::kit::panel(&t)
                    .debug_selector(|| "pin-report".into())
                    .absolute()
                    .left(at.x)
                    .top(at.y)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .flex()
                    .items_start()
                    .child(div().min_w_0().child(view))
                    .child(
                        crate::widgets::kit::close(&t, "pin-close", Some("Esc"))
                            .m(px(size::POPUP_GAP))
                            .on_click(cx.listener(|layer, _, window, cx| layer.leave(window, cx))),
                    )
                    .child(
                        canvas(
                            move |bounds, window, _| {
                                if measured.get() != Some(bounds.size) {
                                    measured.set(Some(bounds.size));
                                    window.refresh();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
            });
        div()
            .id("pin-layer")
            .debug_selector(|| "pin-layer".into())
            .key_context("PinLayer")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .cursor_crosshair()
            .font_family(crate::theme::FAMILY)
            .on_key_down(cx.listener(|layer, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    layer.leave(window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .child(
                img(self.picture.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(t.bg.opacity(VEIL))
                    .shadow(edge_light),
            )
            .children(outline)
            .children(hint)
            .children(area)
            .children(pins)
            .children(report)
            // The pointer and a held press are the window's, wherever
            // they go: over a pin, over the report box, off a pin's ring.
            .child(
                canvas(|_, _, _| (), {
                    let layer = me;
                    move |_, _, window, _| {
                        let moving = layer.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Bubble {
                                moving.update(cx, |l, cx| l.moved_to(e.position, cx));
                            }
                        });
                        let releasing = layer.clone();
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                            if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left
                            {
                                releasing.update(cx, |l, cx| l.released(e.position, window, cx));
                            }
                        });
                    }
                })
                .absolute()
                .inset_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_in_the_picture_is_scaled_to_its_pixels() {
        let spot = Mark::Spot(point(px(100.), px(50.)));
        assert_eq!(spot.in_picture(1.5), (150, 75, 0, 0));
        let area = Mark::Area(Bounds::new(point(px(10.), px(20.)), sz(px(30.), px(40.))));
        assert_eq!(area.in_picture(2.), (20, 40, 60, 80));
    }
}

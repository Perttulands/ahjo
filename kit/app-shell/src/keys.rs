//! The keys panel: every chord live now, searchable, each one a click
//! away. It opens with its own chord, Ctrl+Shift+K, which also answers
//! with shortcuts off, as a layer over the window.

use ahjo_app_kit::Host;
use ahjo_app_kit::chords::{self, Chord, Row};
use ahjo_app_kit::frame::{self, Cover};
use ahjo_app_kit::theme::{size, theme};
use ahjo_app_kit::widgets::field::{FieldEvent, TextField};
use ahjo_app_kit::widgets::{kit, pane};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, Subscription, Window, div, prelude::*, px,
};

/// The panel's layer on the stack.
pub const LAYER: &str = "keys";
/// The panel, and its column of keys.
const PANEL_W: f32 = 680.;
const KEYS_W: f32 = 270.;

pub struct KeysPanel {
    host: Host,
    search: Entity<TextField>,
    chords: Vec<Chord>,
    cursor: usize,
    scroll: gpui::ScrollHandle,
    _search: Subscription,
}

impl KeysPanel {
    pub fn new(host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(cx, "Search shortcuts"));
        let sub = cx.subscribe_in(
            &search,
            window,
            |k: &mut Self, _, ev: &FieldEvent, window, cx| {
                let n = k.rows(cx).len();
                match ev {
                    FieldEvent::Changed => k.cursor = 0,
                    FieldEvent::Down => {
                        k.cursor = (k.cursor + 1).min(n.saturating_sub(1));
                        k.scroll.scroll_to_item(k.cursor);
                    }
                    FieldEvent::Up => {
                        k.cursor = k.cursor.saturating_sub(1);
                        k.scroll.scroll_to_item(k.cursor);
                    }
                    FieldEvent::Submit => {
                        if let Some(row) = k.rows(cx).get(k.cursor).cloned() {
                            k.pick(&row, window, cx);
                        }
                    }
                    _ => {}
                }
                cx.notify();
            },
        );
        Self {
            host,
            search,
            chords: vec![],
            cursor: 0,
            scroll: Default::default(),
            _search: sub,
        }
    }

    /// The chords it lists; `fresh` clears the search.
    pub fn set_chords(&mut self, chords: Vec<Chord>, fresh: bool, cx: &mut Context<Self>) {
        self.chords = chords;
        if fresh {
            self.cursor = 0;
            self.search.update(cx, |f, cx| f.set("", false, cx));
        }
        cx.notify();
    }

    pub fn focus(&self, cx: &gpui::App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }

    fn rows(&self, cx: &gpui::App) -> Vec<Row> {
        chords::filter(&chords::rows(&self.chords), &self.search.read(cx).text)
    }

    /// The panel closes and the chord runs, once this update is over.
    fn pick(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.chords[row.chord].run.clone();
        self.host.close_layer(LAYER, cx);
        window.defer(cx, move |window, cx| run(window, cx));
    }

    fn row(&self, i: usize, r: &Row, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let keys = r.keys.clone();
        let row = r.clone();
        div()
            .id(("keyrow", i))
            .h(px(size::ROW))
            .mx(px(size::ROW_INSET))
            .px(px(size::ROW_PAD - size::ROW_INSET))
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .text_color(if selected { t.text } else { t.text2 })
            .when(selected, |d| d.bg(t.raised))
            .hover(|d| d.bg(t.accent_soft()))
            .child(pane::cell(r.label.clone()))
            .child(div().w(px(KEYS_W)).flex_none().child(keys))
            .on_click(cx.listener(move |k, _, window, cx| k.pick(&row, window, cx)))
            .into_any_element()
    }
}

impl Render for KeysPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        // As tall as the kit lets a card over the window grow.
        let tallest = frame::card_tallest(Cover::Window, window.viewport_size().height);
        let rows = self.rows(cx);
        let cursor = self.cursor.min(rows.len().saturating_sub(1));
        let mut list = pane::scroll("keys-list")
            // The rows take what the window leaves; they scroll only when
            // they do not fit.
            .flex_1()
            .track_scroll(&self.scroll)
            .py(px(size::ROW_INSET));
        for (i, r) in rows.iter().enumerate() {
            list = list.child(self.row(i, r, i == cursor, cx));
        }
        if rows.is_empty() {
            list = list.child(pane::empty(&t, "No shortcut matches.", None));
        }
        // The columns' names.
        let head = div()
            .h(px(size::ROW))
            .px(px(size::ROW_PAD))
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .text_size(px(size::SMALL))
            .text_color(t.dim)
            .child(div().flex_1())
            .child(div().w(px(KEYS_W)).flex_none().child("Keys"));
        // In the shell's card, which draws its frame and close control.
        div().id("keys-panel").child(
            div()
                .w(px(PANEL_W))
                .max_h(tallest)
                .flex()
                .flex_col()
                .child(div().p(px(size::HEAD_PAD)).child(self.search.clone()))
                .child(kit::rule(&t))
                .child(head)
                .child(list)
                // Zoom is no chord but the same everywhere it applies.
                .child(kit::rule(&t))
                .child(
                    div()
                        .debug_selector(|| "keys-zoom".into())
                        .px(px(size::ROW_PAD))
                        .py(px(size::HEAD_GAP))
                        .text_size(px(size::SMALL))
                        .text_color(t.dim)
                        .child(ahjo_app_kit::zoom::HINT),
                ),
        )
    }
}

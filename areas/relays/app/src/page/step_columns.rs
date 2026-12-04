//! How one attempt of a step worked, in the step's panel on a run: what
//! came in, the brief exactly as its seat was sent it, and what it gave
//! (desk AH56). The three stand side by side where the panel is wide
//! enough and one under another where it is not. Each thing that came in
//! or went out opens: a file or folder beside the board, a card in this
//! panel, a long text in full.
use super::*;
use crate::store::{attempts_grid::path_of, step_columns as columns};
use ahjo_app_kit::theme::{Theme, alpha};
use ahjo_relays_contract::{
    AttemptInput, AttemptOutput, Part, Relay, StepAttempt, StepAttempts, brief_parts,
};
use gpui::{AnyElement, HighlightStyle, SharedString, StyledText};
use std::collections::{BTreeMap, HashSet};

/// The narrowest a column stands before the three go one under another.
const COLUMN_MIN: f32 = 260.;
/// How many lines of a text show before the rest is a click away.
const LINES: usize = 6;
/// How many lines of the step's goal show before the rest is.
const GOAL_LINES: usize = 16;

/// Which attempt each step's panel shows, and what is opened out in it.
#[derive(Default)]
pub(super) struct Columns {
    /// The attempt chosen for a step, when not its newest.
    chosen: BTreeMap<String, i64>,
    /// The folds opened and the texts shown in full, by key.
    open: HashSet<String>,
}

impl RelaysPage {
    /// The attempt step `id`'s panel shows.
    pub(super) fn shown_attempt<'a>(
        &self,
        id: &str,
        step: &'a StepAttempts,
    ) -> Option<&'a StepAttempt> {
        columns::shown(step, self.run.columns.chosen.get(id).copied())
    }

    /// The step's attempts to choose from, oldest first, the shown one
    /// filled.
    pub(super) fn attempt_choice(
        &self,
        t: &Theme,
        id: &str,
        step: &StepAttempts,
        shown: i64,
        waiting: &HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(TAB_GAP))
            .child(div().text_color(t.text2).child("Attempt"));
        for attempt in &step.attempts {
            let number = attempt.attempt;
            let selector = format!("run-attempt-choose-{number}");
            let word = crate::store::attempts::outcome_word(crate::store::attempts::outcome(
                attempt, waiting,
            ));
            let step_id = id.to_owned();
            row = row.child(
                kit::option(
                    t,
                    SharedString::from(selector.clone()),
                    number.to_string(),
                    number == shown,
                )
                .debug_selector(move || selector.clone())
                .tooltip(kit::tip(format!("Attempt {number}: {word}")))
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.run.columns.chosen.insert(step_id.clone(), number);
                    page.read_conversations(cx);
                    cx.notify();
                })),
            );
        }
        row
    }

    /// What came in, the brief as sent and what it gave, for one attempt.
    pub(super) fn attempt_columns(
        &self,
        t: &Theme,
        step: &str,
        attempt: &StepAttempt,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(relay) = self.run_relay() else {
            return div();
        };
        let at = format!("{step}/{}", attempt.attempt);
        let column = |label: &'static str, selector: String| {
            div()
                .debug_selector(move || selector)
                .flex_1()
                .flex_basis(px(COLUMN_MIN))
                .min_w(px(COLUMN_MIN))
                .flex()
                .flex_col()
                .gap(px(TAB_GAP))
                .child(kit::label(t, label))
        };
        let mut came = column("Came in", format!("run-came-in-{at}"));
        for (index, input) in attempt.inputs.iter().enumerate() {
            came = came.child(self.input_card(t, relay, &at, index, input, cx));
        }
        if attempt.inputs.is_empty() {
            came = came.child(div().text_color(t.dim).child("Nothing came in."));
        }
        let told = self.told(t, relay, &at, step, attempt, cx);
        let mut gave = column("Gave", format!("run-gave-{at}"));
        for (index, output) in attempt.outputs.iter().enumerate() {
            gave = gave.child(self.output_card(t, relay, step, &at, index, output, cx));
        }
        if attempt.outputs.is_empty() {
            gave = gave.child(
                div()
                    .text_color(t.dim)
                    .child(match attempt.status.as_str() {
                        "running" => "Nothing yet.",
                        "stopped" => "Stopped before it gave anything.",
                        _ => "Nothing recorded.",
                    }),
            );
        }
        div()
            .pt(px(PAD))
            .flex()
            .flex_wrap()
            .items_start()
            .gap(px(PAD))
            .child(came)
            .child(told.flex_grow(2.))
            .child(gave)
    }

    /// One thing that came in: its name, where it came from, and what it
    /// held.
    fn input_card(
        &self,
        t: &Theme,
        relay: &Relay,
        at: &str,
        index: usize,
        input: &AttemptInput,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = format!("{at}/in/{index}");
        let mut from = format!("from {}", relay.card_name(&input.from));
        if input.from_attempt > 0 {
            from = format!("{from}, attempt {}", input.from_attempt);
        }
        let (card, attempt) = (input.from.clone(), input.from_attempt);
        let mut item = item_card(t, &input.name).child(
            link(t, format!("run-in-from-{key}"), from, t.text2)
                .tooltip(kit::tip("Open it here"))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if attempt > 0 {
                        page.run.columns.chosen.insert(card.clone(), attempt);
                    }
                    page.open_run_card(&card, cx);
                })),
        );
        if !input.gate.is_empty() {
            let gate = input.gate.clone();
            item = item.child(
                link(
                    t,
                    format!("run-in-gate-{key}"),
                    format!("sent back by {}", relay.card_name(&input.gate)),
                    t.fail,
                )
                .tooltip(kit::tip("Open the gate here"))
                .on_click(cx.listener(move |page, _, _, cx| page.open_run_card(&gate, cx))),
            );
            if let Some(feedback) = &input.feedback {
                item = item.child(self.text_block(t, &format!("{key}/why"), &feedback.text, cx));
            }
        }
        item.child(self.value(t, &key, &input.path, &input.text.text, cx))
    }

    /// One output: its port, where it went, and what it held.
    #[allow(clippy::too_many_arguments)]
    fn output_card(
        &self,
        t: &Theme,
        relay: &Relay,
        step: &str,
        at: &str,
        index: usize,
        output: &AttemptOutput,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = format!("{at}/out/{index}");
        let name = if output.label.is_empty() {
            &output.port_id
        } else {
            &output.label
        };
        let mut item = item_card(t, name);
        let from = format!("{step}:{}", output.port_id);
        let mut to = div().flex().flex_wrap().gap_x(px(TAB_GAP));
        let mut went = false;
        for (n, wire) in relay.wires.iter().filter(|w| w.from == from).enumerate() {
            let card = wire.to.split(':').next().unwrap_or(&wire.to).to_owned();
            let words = format!("to {}", relay.card_name(&card));
            went = true;
            to = to.child(
                link(t, format!("run-out-to-{key}-{n}"), words, t.text2)
                    .tooltip(kit::tip("Open it here"))
                    .on_click(cx.listener(move |page, _, _, cx| page.open_run_card(&card, cx))),
            );
        }
        if went {
            item = item.child(to);
        }
        let path = path_of(output).unwrap_or_default();
        item.child(self.value(t, &key, &path, &output.text.text, cx))
    }

    /// What an input or output held: its path, which opens beside the
    /// board, or its text, the first lines and the rest a click away.
    fn value(
        &self,
        t: &Theme,
        key: &str,
        path: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let node = self.state.selected.as_ref().map(|(node, _)| node.clone());
        if let (false, Some(node)) = (path.is_empty(), node) {
            let path = path.to_owned();
            let mut shown = div().flex().flex_col().gap(px(EDGE)).child(
                link(
                    t,
                    format!("run-open-{key}"),
                    crate::store::words::middle(&path),
                    t.accent,
                )
                .tooltip(kit::tip(format!("Open {path} beside the board")))
                .on_click(cx.listener(move |page, _, _, cx| page.open_beside(&node, &path, cx))),
            );
            // A file's summary says more than its path.
            let words = text.trim();
            if !words.is_empty() && words != path_text(text) {
                shown = shown.child(self.text_block(t, key, words, cx));
            }
            return shown.into_any_element();
        }
        self.text_block(t, key, text, cx).into_any_element()
    }

    /// A text: its first lines, and the rest shown on a click.
    fn text_block(&self, t: &Theme, key: &str, text: &str, cx: &mut Context<Self>) -> Div {
        let shown = self.shown_text(key, text, LINES);
        let selector = format!("run-text-{key}");
        let body = div()
            .debug_selector(move || selector)
            .text_color(t.text)
            .child(shown.to_owned());
        self.clamped(t, key, text, shown, body, cx)
    }

    /// What of `text` shows: all of it once `key` is open, else its head.
    fn shown_text<'a>(&self, key: &str, text: &'a str, lines: usize) -> &'a str {
        if self.run.columns.open.contains(key) {
            text.trim_end()
        } else {
            columns::head(text, lines)
        }
    }

    /// `body`, showing `shown` of `text`, with what shows the rest of it or
    /// cuts it again when there is more than its head.
    fn clamped(
        &self,
        t: &Theme,
        key: &str,
        text: &str,
        shown: &str,
        body: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.run.columns.open.contains(key);
        if !open && shown.len() >= text.trim_end().len() {
            return body;
        }
        let words = if open { "Show less" } else { "Show all" };
        div()
            .flex()
            .flex_col()
            .gap(px(EDGE))
            .child(body)
            .child(self.toggle(t, key, words.into(), cx))
    }

    /// Words that open what `key` names, or fold it again.
    fn toggle(
        &self,
        t: &Theme,
        key: &str,
        words: String,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let toggled = key.to_owned();
        let selector = format!("run-fold-{key}");
        kit::link(t, SharedString::from(selector.clone()), words, t.text2)
            .debug_selector(move || selector.clone())
            .on_click(cx.listener(move |page, _, _, cx| {
                let open = &mut page.run.columns.open;
                if !open.remove(&toggled) {
                    open.insert(toggled.clone());
                }
                cx.notify();
            }))
    }

    /// The brief each seat was sent, exactly as sent, with what came in
    /// marked where it stands and Ahjo's own frame folded; a command step's
    /// command.
    fn told(
        &self,
        t: &Theme,
        relay: &Relay,
        at: &str,
        step: &str,
        attempt: &StepAttempt,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut told = div()
            .debug_selector({
                let at = at.to_owned();
                move || format!("run-told-{at}")
            })
            .flex_1()
            .flex_basis(px(COLUMN_MIN))
            .min_w(px(COLUMN_MIN))
            .flex()
            .flex_col()
            .gap(px(TAB_GAP));
        if let Some(command) = &attempt.command {
            return told.child(kit::label(t, "Ran")).child(
                div()
                    .p(px(TAB_GAP))
                    .rounded(px(size::RADIUS))
                    .bg(t.term_bg)
                    .text_color(t.term_fg)
                    .text_size(px(size::SMALL))
                    .child(command.command.clone()),
            );
        }
        let values: Vec<&str> = attempt.inputs.iter().map(columns::value).collect();
        let several = attempt.seats.len() > 1;
        for seat in &attempt.seats {
            let label = if several {
                let name = relay
                    .step(step)
                    .and_then(|s| s.seats.iter().find(|s| s.id == seat.seat_id))
                    .map(|s| crate::store::words::seat_label(s).to_owned())
                    .unwrap_or_else(|| seat.seat_id.clone());
                format!("Brief as sent · {name}")
            } else {
                "Brief as sent".into()
            };
            told = told.child(kit::label(t, label));
            let Some(brief) = &seat.brief else {
                told = told.child(
                    div()
                        .text_color(t.dim)
                        .child("The node no longer keeps it."),
                );
                continue;
            };
            let key = format!("{at}/brief/{}", seat.seat_id);
            let mut sheet = div()
                .flex()
                .flex_col()
                .gap(px(TAB_GAP))
                .p(px(TAB_GAP))
                .rounded(px(size::RADIUS))
                .border_1()
                .border_color(t.divider)
                .text_size(px(size::SMALL));
            for (index, part) in brief_parts(&brief.text).into_iter().enumerate() {
                let text = part.text.trim_matches('\n');
                if text.trim().is_empty() {
                    continue;
                }
                let key = format!("{key}/{index}");
                let open = self.run.columns.open.contains(&key);
                if part.part == Part::Frame {
                    // Ahjo's own lines, the same around every brief, fold
                    // so the step's own words stand out.
                    let lines = text.lines().count();
                    let words = format!(
                        "{} Ahjo's frame · {lines} lines",
                        if open { "▾" } else { "▸" }
                    );
                    let mut frame = div().flex().flex_col().gap(px(EDGE)).child(
                        self.toggle(t, &key, words, cx)
                            .tooltip(kit::tip("What Ahjo writes around every brief")),
                    );
                    if open {
                        let selector = format!("run-brief-{key}");
                        frame = frame.child(
                            div()
                                .debug_selector(move || selector)
                                .text_color(t.dim)
                                .child(text.to_owned()),
                        );
                    }
                    sheet = sheet.child(frame);
                    continue;
                }
                let colour = if part.part == Part::Inputs {
                    t.text2
                } else {
                    t.text
                };
                let shown = self.shown_text(&key, text, GOAL_LINES);
                // Marked in the whole part, so a value the cut runs through
                // is marked as far as it shows.
                let marks: Vec<_> = columns::marks(text, &values)
                    .into_iter()
                    .filter(|r| r.start < shown.len())
                    .map(|r| r.start..r.end.min(shown.len()))
                    .collect();
                let style = HighlightStyle {
                    background_color: Some(alpha(t.accent, 0.16)),
                    color: Some(t.text),
                    ..Default::default()
                };
                let selector = format!("run-brief-{key}");
                let body = div()
                    .debug_selector(move || selector)
                    .text_color(colour)
                    .child(
                        StyledText::new(SharedString::from(shown.to_owned()))
                            .with_highlights(marks.into_iter().map(|r| (r, style))),
                    );
                sheet = sheet.child(self.clamped(t, &key, text, shown, body, cx));
            }
            told = told.child(sheet);
        }
        if attempt.seats.is_empty() {
            told = told
                .child(kit::label(t, "Brief as sent"))
                .child(div().text_color(t.dim).child("Not sent yet."));
        }
        told
    }
}

/// A card for one thing that came in or went out, its name on top.
fn item_card(t: &Theme, name: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(EDGE))
        .p(px(TAB_GAP))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(t.divider)
        .bg(t.raised)
        .text_size(px(size::SMALL))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(size::TEXT))
                .child(name.to_owned()),
        )
}

/// `kit::link`, found in tests by its id.
fn link(
    t: &Theme,
    id: String,
    words: impl Into<SharedString>,
    colour: gpui::Hsla,
) -> gpui::Stateful<Div> {
    let selector = id.clone();
    kit::link(t, SharedString::from(id), words, colour).debug_selector(move || selector)
}

/// A text that is one path alone, as written.
fn path_text(text: &str) -> &str {
    text.trim()
}

//! The one quiet offer to tidy up, at the top of the Sessions rail: ended
//! sessions still in windows, and sessions quiet a day or more. Its button
//! opens the list: the sessions that can end, selected, and those kept,
//! each with why; a click takes one out or puts it in, Ctrl+click and
//! Shift+click as in the rail, and one button ends what is selected. Who
//! sends to a session (scheduled prompts, running relays) is read from its
//! node when the list opens, not before. Waved away, the offer stays quiet
//! until something new joins (`store::tidy`).

use super::page::{Act, Terminals, now_ms};
use super::surface::{Surface, TIDY};
use crate::store::selection::Pick;
use crate::store::sessions::{Key, ago};
use crate::store::tidy::{self, Row, Senders, Tidy};
use crate::store::workspace::{Binding, TileState};
use crate::theme::{size, theme};
use ahjo_app_kit::popup::OpensPopup;
use ahjo_app_kit::widgets::kit::{self, Kind};
use ahjo_app_kit::widgets::pane;
use ahjo_core::NodeId;
use ahjo_relays_contract::run_commands::RunList;
use ahjo_scheduled_contract::commands::{ListedPrompt, ScheduledList};
use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px};

/// The list while it is open: who sends to sessions, as read when it
/// opened, and what is selected.
#[derive(Default)]
pub struct TidyList {
    /// Reads still on their way.
    pub reads: usize,
    pub senders: Senders,
    /// Reads that failed, in words: the sessions they would name are not
    /// known to be kept, so nothing starts selected.
    pub failed: Vec<String>,
    pub pick: Pick,
}

impl Terminals {
    /// What could be cleared now, with who sends to sessions as last read.
    pub fn tidy(&self) -> Tidy {
        let ended = |k: &Key| {
            matches!(
                self.fleet.tile(Some(&Binding {
                    key: k.clone(),
                    pane: None,
                })),
                TileState::Ended(_)
            ) && !self.restarting.contains(k)
        };
        tidy::find(
            &self.settings.workspace,
            ended,
            &self.fleet.all,
            now_ms(),
            &self.tidy_list.senders,
        )
    }

    /// Opens the list, and reads from each node of a quiet session which
    /// scheduled prompts and running relays send to its sessions.
    pub fn open_tidy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut nodes: Vec<String> = self
            .tidy()
            .rows
            .iter()
            .map(|r| r.key.node.clone())
            .collect();
        nodes.sort();
        nodes.dedup();
        self.tidy_list = TidyList {
            reads: 2 * nodes.len(),
            ..Default::default()
        };
        for node in nodes {
            let task = self.host.call(
                NodeId(node.clone()),
                ScheduledList {
                    full: None,
                    reads: None,
                },
                cx,
            );
            let n = node.clone();
            cx.spawn(async move |page, cx| {
                let answer = task.await;
                let _ = page.update(cx, |p, cx| {
                    match answer {
                        Ok(listed) => {
                            for l in listed.scheduled_prompts {
                                let ListedPrompt::Summary(s) = l else {
                                    continue;
                                };
                                if s.paused || s.next_send.is_none() {
                                    continue;
                                }
                                for label in &s.sessions {
                                    (p.tidy_list.senders.scheduled).push((
                                        n.clone(),
                                        label.clone(),
                                        s.name.clone(),
                                    ));
                                }
                            }
                        }
                        Err(e) => p
                            .tidy_list
                            .failed
                            .push(format!("scheduled prompts on {n}: {}", e.message)),
                    }
                    p.tidy_read(cx);
                });
            })
            .detach();
            let task = self.host.call(
                NodeId(node.clone()),
                RunList {
                    relay: None,
                    from: Some(now_ms()),
                    until: None,
                },
                cx,
            );
            cx.spawn(async move |page, cx| {
                let answer = task.await;
                let _ = page.update(cx, |p, cx| {
                    match answer {
                        Ok(listed) => {
                            for r in listed.runs.into_iter().filter(|r| !r.r#final) {
                                for s in &r.sessions {
                                    (p.tidy_list.senders.relays).push((
                                        node.clone(),
                                        s.session_name.clone(),
                                        r.relay_slug.clone(),
                                    ));
                                }
                            }
                        }
                        Err(e) => p
                            .tidy_list
                            .failed
                            .push(format!("relays on {node}: {}", e.message)),
                    }
                    p.tidy_read(cx);
                });
            })
            .detach();
        }
        if self.tidy_list.reads == 0 {
            self.tidy_list.pick = self.tidy().opening_pick();
        }
        self.open(Surface::Tidy, window, cx);
    }

    /// One read came back; once all have, the list opens with what can
    /// end selected, or nothing when a read failed.
    fn tidy_read(&mut self, cx: &mut Context<Self>) {
        self.tidy_list.reads = self.tidy_list.reads.saturating_sub(1);
        if self.tidy_list.reads == 0 {
            for f in &self.tidy_list.failed {
                log::warn!("tidy could not read {f}");
            }
            if self.tidy_list.failed.is_empty() {
                self.tidy_list.pick = self.tidy().opening_pick();
            }
        }
        cx.notify();
    }

    /// Ends the selected sessions and closes the list.
    pub fn end_tidy(&mut self, cx: &mut Context<Self>) {
        let keys = self.tidy().to_end(&self.tidy_list.pick);
        self.kill_sessions(&keys, true);
        self.host.close_layer(TIDY, cx);
    }

    /// The offer, when there is something new to tidy.
    pub(super) fn render_tidy(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tidy = self.tidy();
        if tidy.is_empty() || !tidy.news(&self.settings.tidy_seen) {
            return None;
        }
        let t = theme(cx).clone();
        Some(
            div()
                .id("tidy")
                .debug_selector(|| "tidy".into())
                .mx(px(8.))
                .mb(px(6.))
                .px(px(8.))
                .py(px(4.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(size::RADIUS))
                .border_1()
                .border_color(t.divider)
                .text_size(px(size::SMALL))
                .text_color(t.text2)
                .child(div().flex_1().min_w_0().child(tidy.line()))
                .child(
                    kit::button(&t, "tidy-open", "Tidy…", Kind::Quiet)
                        .debug_selector(|| "tidy-open".into())
                        .on_click(cx.listener(|s, _, window, cx| s.act(Act::OpenTidy, window, cx))),
                )
                .child(
                    kit::cross(&t, "tidy-later")
                        .tooltip(kit::tip("Not now: asks again when there is more"))
                        .on_click(
                            cx.listener(|s, _, window, cx| s.act(Act::TidyLater, window, cx)),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The list's card: what can end, what is kept and why, and the button.
    pub(super) fn render_tidy_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let tidy = self.tidy();
        let reading = self.tidy_list.reads > 0;
        let to_end = if reading {
            vec![]
        } else {
            tidy.to_end(&self.tidy_list.pick)
        };
        let mut body = pane::scroll("tidy-rows").flex_1().pb(px(size::ROW_INSET));
        let can: Vec<&Row> = tidy.can_end().collect();
        let kept: Vec<&Row> = tidy.kept().collect();
        if reading {
            body = body.child(pane::empty(
                &t,
                "Reading who sends to these sessions…",
                None,
            ));
        } else {
            for f in &self.tidy_list.failed {
                body = body.child(
                    div()
                        .px(px(size::ROW_PAD))
                        .py(px(4.))
                        .text_size(px(size::SMALL))
                        .text_color(t.error)
                        .child(format!("Could not read {f}. Nothing is selected: a session it sends to may be among these.")),
                );
            }
            if !can.is_empty() {
                body = body.child(pane::section(&t, "Can end").px(px(size::ROW_PAD)));
                for r in &can {
                    body = body.child(self.tidy_row(r, cx));
                }
            }
            if !kept.is_empty() {
                body = body.child(pane::section(&t, "Kept").px(px(size::ROW_PAD)).pt(px(8.)));
                for r in &kept {
                    body = body.child(self.tidy_row(r, cx));
                }
            }
        }
        let n = to_end.len();
        let mut foot = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .px(px(size::HEAD_PAD))
            .py(px(8.))
            .border_t_1()
            .border_color(t.divider);
        if !tidy.ended.is_empty() {
            let ended = tidy.ended.clone();
            let words = match ended.len() {
                1 => "Clear 1 ended tag".to_string(),
                n => format!("Clear {n} ended tags"),
            };
            foot = foot.child(
                pane::act(&t, "tidy-clear", words)
                    .tooltip(kit::tip(format!(
                        "Takes {} out of their windows",
                        names(&ended)
                    )))
                    .on_click(cx.listener(move |s, _, window, cx| {
                        s.act(Act::ClearEnded(ended.clone()), window, cx)
                    })),
            );
        }
        foot = foot.child(div().flex_1());
        let label = match n {
            0 => "End sessions".to_string(),
            1 => "End 1 session".to_string(),
            n => format!("End {n} sessions"),
        };
        let mut end = kit::button(&t, "tidy-end", label.clone(), Kind::Primary)
            .debug_selector(|| "tidy-end".into());
        if n == 0 {
            end = end.opacity(ahjo_app_kit::theme::fade::IDLE);
        } else {
            end = end.on_popup(
                MouseButton::Left,
                self.press_opens_menu(move |p, _| {
                    vec![p.acts().row(label.clone(), Act::EndTidy).danger()]
                }),
            );
        }
        foot = foot.child(end);
        div()
            .id("tidy-list")
            .debug_selector(|| "tidy-list".into())
            .w(px(460.))
            .max_h(px(560.))
            .flex()
            .flex_col()
            .child(pane::head(&t).child(pane::title(&t, "Quiet a day or more")))
            .child(body)
            .child(foot)
            .into_any_element()
    }

    fn tidy_row(&self, r: &Row, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let text = r.key.text();
        let selected = self.tidy_list.pick.has(&text);
        let may_end = r.keep.as_ref().is_none_or(tidy::Keep::may_end);
        let why = match &r.keep {
            Some(k) => k.words(),
            None => format!("quiet {}", ago(r.quiet)),
        };
        let id = format!("tidy-row-{text}");
        let mut row = pane::row(&t, gpui::ElementId::Name(id.clone().into()), false)
            .debug_selector(move || id.clone())
            .when(selected, |d| d.bg(t.accent_light()).text_color(t.text))
            .child(pane::cell(r.key.name.clone()))
            .child(pane::meta(&t, why, None));
        if may_end {
            row = row.on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                let tidy = s.tidy();
                tidy.click(&mut s.tidy_list.pick, &text, e.modifiers().shift);
                cx.notify();
            }));
        } else {
            row = row.cursor_default();
        }
        row.into_any_element()
    }
}

fn names(keys: &[Key]) -> String {
    let names: Vec<&str> = keys.iter().map(|k| k.name.as_str()).collect();
    names.join(", ")
}

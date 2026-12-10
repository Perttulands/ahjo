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
use crate::store::tidy::{self, Row, Sender, Senders, Tidy};
use crate::store::workspace::{Binding, TileState};
use crate::theme::{size, theme};
use ahjo_app_kit::menu::MenuRow;
use ahjo_app_kit::popup::{self, OpensPopup, Spot};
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
    /// Which opening this is: a read answers only the opening that asked.
    pub opening: u64,
    /// Reads still on their way.
    pub reads: usize,
    pub senders: Senders,
    /// Reads that failed, in words: the sessions they would name are not
    /// known to be kept, so nothing starts selected.
    pub failed: Vec<String>,
    pub pick: Pick,
}

/// Which list a read fills.
#[derive(Clone, Copy)]
enum Read {
    Scheduled,
    Relays,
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
        let mut nodes: Vec<String> = (self.tidy().rows.iter())
            .map(|r| r.key.node.clone())
            .collect();
        nodes.sort();
        nodes.dedup();
        let opening = self.tidy_list.opening + 1;
        self.tidy_list = TidyList {
            opening,
            reads: 2 * nodes.len(),
            ..Default::default()
        };
        for node in nodes {
            let scheduled = self.host.call(
                NodeId(node.clone()),
                ScheduledList {
                    full: None,
                    reads: None,
                },
                cx,
            );
            let relays = self.host.call(
                NodeId(node.clone()),
                RunList {
                    relay: None,
                    from: Some(now_ms()),
                    until: None,
                },
                cx,
            );
            let on = node.clone();
            cx.spawn(async move |page, cx| {
                let answer = scheduled.await.map(|listed| {
                    (listed.scheduled_prompts.into_iter())
                        .filter_map(|l| match l {
                            ListedPrompt::Summary(s) if !s.paused && s.next_send.is_some() => {
                                Some(s)
                            }
                            _ => None,
                        })
                        .flat_map(|s| {
                            let on = on.clone();
                            let name = s.name.clone();
                            (s.sessions.into_iter()).map(move |session| Sender {
                                node: on.clone(),
                                session,
                                name: name.clone(),
                            })
                        })
                        .collect()
                });
                let _ = page.update(cx, |p, cx| {
                    p.tidy_read(opening, Read::Scheduled, &on, answer, cx)
                });
            })
            .detach();
            cx.spawn(async move |page, cx| {
                let answer = relays.await.map(|listed| {
                    (listed.runs.into_iter().filter(|r| !r.r#final))
                        .flat_map(|r| {
                            let on = node.clone();
                            (r.sessions.into_iter()).map(move |s| Sender {
                                node: on.clone(),
                                session: s.session_name,
                                name: r.relay_slug.clone(),
                            })
                        })
                        .collect()
                });
                let _ = page.update(cx, |p, cx| {
                    p.tidy_read(opening, Read::Relays, &node, answer, cx)
                });
            })
            .detach();
        }
        if self.tidy_list.reads == 0 {
            self.tidy_list.pick = self.tidy().opening_pick();
        }
        self.open(Surface::Tidy, window, cx);
    }

    /// One read came back for `opening`; once all have, the list opens
    /// with what can end selected, or nothing when a read failed. A read
    /// for an earlier opening is dropped.
    fn tidy_read(
        &mut self,
        opening: u64,
        read: Read,
        node: &str,
        answer: Result<Vec<Sender>, ahjo_core::Error>,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.tidy_list;
        if opening != list.opening {
            return;
        }
        match (read, answer) {
            (Read::Scheduled, Ok(s)) => list.senders.scheduled.extend(s),
            (Read::Relays, Ok(s)) => list.senders.relays.extend(s),
            (Read::Scheduled, Err(e)) => {
                (list.failed).push(format!("scheduled prompts on {node}: {}", e.message))
            }
            (Read::Relays, Err(e)) => list.failed.push(format!("relays on {node}: {}", e.message)),
        }
        list.reads = list.reads.saturating_sub(1);
        if list.reads == 0 {
            for f in &list.failed {
                log::warn!("tidy could not read {f}");
            }
            if list.failed.is_empty() {
                self.tidy_list.pick = self.tidy().opening_pick();
            }
        }
        cx.notify();
    }

    /// Asks, beside the button pressed at `at`, before killing the
    /// selected sessions.
    fn confirm_tidy(&mut self, at: Spot, cx: &mut Context<Self>) {
        let n = self.tidy().to_end(&self.tidy_list.pick).len();
        if n == 0 {
            return;
        }
        let page = cx.entity().downgrade();
        let row = MenuRow::new(kill_words(n), move |_, cx| {
            let _ = page.update(cx, |p, cx| p.end_tidy(cx));
        });
        self.host.confirm(at, row, cx);
    }

    /// Kills the selected sessions and closes the list.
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
        let mut end = kit::button(&t, "tidy-end", kill_words(n), Kind::Primary)
            .debug_selector(|| "tidy-end".into());
        if n == 0 {
            end = end.opacity(ahjo_app_kit::theme::fade::IDLE);
        } else {
            end = end.on_popup(
                MouseButton::Left,
                popup::to_page(cx.entity().downgrade(), |p, at, _, cx| {
                    p.confirm_tidy(at, cx)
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
        if r.may_end() {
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

/// The kill button's words, for `n` selected sessions.
fn kill_words(n: usize) -> String {
    match n {
        0 => "Kill sessions".to_string(),
        1 => "Kill 1 session".to_string(),
        n => format!("Kill {n} sessions"),
    }
}

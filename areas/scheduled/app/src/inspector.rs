//! The inspector: the operation chosen on the week, in the panel. What it
//! is for, who does it, where, when, how it stands and what happened each
//! time; for a prompt, what can be done to it.

use ahjo_app_kit::Ask;
use ahjo_app_kit::menu::MenuRow;
use ahjo_app_kit::panel::PanelView;
use ahjo_app_kit::popup::Spot;
use ahjo_app_kit::theme::{Theme, size, theme};
use ahjo_app_kit::widgets::kit;
use ahjo_app_kit::widgets::pane::{self, Col};
use ahjo_core::NodeId;
use ahjo_host_contract::{HostTimer, HostTimerScope};
use ahjo_scheduled_contract::{SUCCESS, ScheduledPrompt};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Render, SharedString,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use jiff::Timestamp;

use crate::editor::{target_key, target_name};
use crate::form;
use crate::ops::{Band, Kind, OperationKey, Ops, State};
use crate::page::{Act, ScheduledPage, local};
use crate::tokens::*;
use crate::view::{kind_mark, state_colour, state_word};

/// The inspector's name among the page's panel contents.
pub const PANEL: &str = "operation";

/// What happened each time: when, how it went, what it came to.
const TIMES: [Col; 2] = [Col::fixed("When", SEND_WHEN_W), Col::fill("What happened")];

/// The panel's content: draws what the page has chosen.
pub struct Inspector {
    page: WeakEntity<ScheduledPage>,
    focus: FocusHandle,
    _page: Subscription,
}

impl Inspector {
    pub fn new(page: &Entity<ScheduledPage>, cx: &mut Context<Self>) -> Self {
        Inspector {
            page: page.downgrade(),
            focus: cx.focus_handle(),
            _page: cx.observe(page, |_, _, cx| cx.notify()),
        }
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self
            .page
            .update(cx, |p, cx| p.inspector(window, cx))
            .unwrap_or_else(|_| div().into_any_element());
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .child(pane::panel_detail(
                theme(cx),
                "operation-inspector",
                None,
                body,
            ))
    }
}

impl PanelView for Inspector {
    fn head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.page
            .update(cx, |p, cx| p.inspector_head(window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }

    fn may_close(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let _ = self.page.update(cx, |p, cx| p.unchoose(cx));
        true
    }

    fn focus(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl ScheduledPage {
    /// The chosen operation, as the week shown has it.
    fn inspected(&self) -> Option<(OperationKey, std::rc::Rc<Ops>)> {
        let key = self.chosen.clone()?;
        let ops = self.readings.ops();
        ops.operation(&key)?;
        Some((key, ops))
    }

    /// The panel's head: the operation's name, and for a prompt its acts.
    pub(crate) fn inspector_head(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some((key, ops)) = self.inspected() else {
            return pane::title(&t, "Gone").into_any_element();
        };
        let op = ops.operation(&key).expect("inspected");
        let head = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .child(kind_mark(&t, key.kind, state_colour(&t, op.state), true))
            .child(pane::title(&t, op.name.clone()));
        let Some(prompt) = (key.kind == Kind::Prompt)
            .then(|| self.readings.prompt(&key.node, &key.id).cloned())
            .flatten()
        else {
            return head.into_any_element();
        };
        let busy = self.state.busy;
        let node = key.node.clone();
        let (edit_node, edit_id) = (node.clone(), prompt.id.clone());
        let (send_node, send) = (node.clone(), prompt.clone());
        let (pause_node, pause) = (node.clone(), prompt.clone());
        let (more_node, more) = (node.clone(), prompt.clone());
        let paused = prompt.paused;
        head.child(
            pane::act(&t, "prompt-edit", "Edit")
                .debug_selector(|| "prompt-edit".into())
                .on_click(cx.listener(move |page, e: &ClickEvent, window, cx| {
                    let spot = Spot::at(e.position(), cx);
                    page.edit(&edit_node, &edit_id, spot, window, cx)
                })),
        )
        .child(
            pane::act(&t, "prompt-send", "Send now")
                .debug_selector(|| "prompt-send".into())
                .tooltip(kit::tip("Send the prompt now"))
                .when(busy, |b| b.opacity(BUSY))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if !page.state.busy {
                        page.act(&send_node, &send, Act::Send, cx)
                    }
                })),
        )
        .child(
            pane::act(&t, "prompt-pause", if paused { "Resume" } else { "Pause" })
                .debug_selector(move || format!("prompt-pause-{paused}"))
                .when(busy, |b| b.opacity(BUSY))
                .on_click(cx.listener(move |page, _, _, cx| {
                    if !page.state.busy {
                        let verb = if pause.paused {
                            Act::Resume
                        } else {
                            Act::Pause
                        };
                        page.act(&pause_node, &pause, verb, cx)
                    }
                })),
        )
        .child(
            pane::act(&t, "prompt-more", "…")
                .debug_selector(|| "prompt-more".into())
                .on_click(cx.listener(move |page, e: &ClickEvent, _, cx| {
                    let rows = page.prompt_menu(&more_node, &more, e.position(), cx);
                    page.host.menu(rows, e.position(), cx);
                })),
        )
        .into_any_element()
    }

    /// What the "…" offers: the actions a prompt needs now and then.
    fn prompt_menu(
        &self,
        node: &str,
        prompt: &ScheduledPrompt,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<MenuRow> {
        let page = cx.entity().downgrade();
        let (dup_node, dup) = (node.to_string(), prompt.id.clone());
        let duplicate = MenuRow::new("Duplicate", {
            let page = page.clone();
            move |window, cx| {
                let spot = Spot::at(at, cx);
                let _ = page.update(cx, |p, cx| p.duplicate(&dup_node, &dup, spot, window, cx));
            }
        });
        let (del_node, del) = (node.to_string(), prompt.id.clone());
        let delete = MenuRow::new("Delete", move |_, cx| {
            let _ = page.update(cx, |p, cx| p.delete(&del_node, &del, cx));
        })
        .danger();
        vec![duplicate, delete]
    }

    /// The panel's body for the chosen operation.
    pub(crate) fn inspector(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some((key, ops)) = self.inspected() else {
            return pane::empty(
                &t,
                "This operation is not in the week shown any more.",
                None,
            )
            .into_any_element();
        };
        let op = ops.operation(&key).expect("inspected").clone();
        let several = self.host.nodes(cx).len() > 1;
        let mut lines = div().flex().flex_col();
        let state = div()
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .text_color(state_colour(&t, op.state))
            .child(state_word(op.state));
        lines = lines.child(pane::line(
            &t,
            "State",
            state.when(!op.status.is_empty(), |d| {
                d.child(div().text_color(t.text2).child(op.status.clone()))
            }),
        ));
        let body = match key.kind {
            Kind::Prompt => {
                let Some(prompt) = self.readings.prompt(&key.node, &key.id).cloned() else {
                    return div().into_any_element();
                };
                self.prompt_body(&t, &key.node, &prompt, lines, cx)
            }
            Kind::Timer => {
                let timer = self.readings.timer(&key.node, &key.id).cloned();
                match timer {
                    Some(timer) => self.timer_body(&t, &key.node, &timer, &ops, &key, lines),
                    None => div(),
                }
            }
        };
        let node = several.then(|| {
            div()
                .text_color(t.text2)
                .child(format!("On {}", self.node_name(&key.node, cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(size::SECTION_GAP))
            .children(self.notices(&t))
            .children(node)
            .child(body)
            .into_any_element()
    }

    fn prompt_body(
        &self,
        t: &Theme,
        node: &str,
        prompt: &ScheduledPrompt,
        lines: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let now = Timestamp::now();
        let mut when = form::describe(&prompt.schedule);
        let zone = &prompt.schedule.timezone;
        // "Local" is the node's own zone, as CHROTE writes it.
        if !zone.is_empty() && zone != "Local" && *zone != form::local_zone() {
            when = format!("{when} · {zone}");
        }
        // The next send as it goes, and where it was moved from.
        let next = match prompt.next_scheduled_send(now) {
            Err(e) => format!("Its changed sends do not read: {e}"),
            Ok(Some(send)) if prompt.live() => {
                let mut next = format!(
                    "{} ({})",
                    form::when(Some(send.effective)),
                    form::countdown(Some(send.effective), now)
                );
                if send.nominal != send.effective {
                    next = format!("{next} · moved from {}", form::when(Some(send.nominal)));
                }
                next
            }
            _ if !prompt.held.is_empty() => "Not until it is let go".into(),
            _ if prompt.paused => "Not while paused".into(),
            _ if !prompt.enabled => "Not while off".into(),
            _ => "Nothing more: it has sent".into(),
        };
        let mut lines = lines
            .child(pane::line(t, "Schedule", div().child(when)))
            .child(pane::line(t, "Next", div().child(next)))
            .child(pane::line(
                t,
                "Sends to",
                self.sends_to(t, node, prompt, cx),
            ));
        if !prompt.held.is_empty() {
            lines = lines.child(pane::line(
                t,
                "Held back",
                div().text_color(t.needs).child(prompt.held.clone()),
            ));
        }
        let sends: Vec<AnyElement> = prompt
            .recent_sends
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let ok = r.status == SUCCESS;
                let mut result = form::result(&r.status, &r.message);
                let missed: Vec<&str> = r
                    .targets
                    .iter()
                    .filter(|x| x.status != SUCCESS)
                    .map(|x| x.session_name.as_str())
                    .collect();
                if !missed.is_empty() && missed.len() < r.targets.len() {
                    result = format!("{result} (missed {})", missed.join(", "));
                }
                if r.trigger == "manual" {
                    result = format!("{result} · Send now");
                }
                // Newest first: 0 is the latest send.
                let selector = format!("prompt-history-{i}-{}", r.status);
                time_row(
                    t,
                    form::when(Some(r.started_at)),
                    if ok { State::Done } else { State::Failed },
                    result,
                )
                .debug_selector(move || selector)
                .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(size::SECTION_GAP))
            .child(lines)
            .child(
                pane::section(t, "Prompt").child(
                    div()
                        .whitespace_normal()
                        .text_color(t.text)
                        .child(prompt.prompt.clone()),
                ),
            )
            .child(history(t, "Sends, newest first", "Never sent yet.", sends))
    }

    fn timer_body(
        &self,
        t: &Theme,
        node: &str,
        timer: &HostTimer,
        ops: &Ops,
        key: &OperationKey,
        lines: Div,
    ) -> Div {
        let when = |ms: Option<u64>| {
            form::when(ms.and_then(|ms| Timestamp::from_millisecond(ms as i64).ok()))
        };
        // As systemd gave them, Unix ms, for a test to tell one reading
        // from another.
        let word = |ms: Option<u64>| ms.map_or("none".to_string(), |ms| ms.to_string());
        let (next, last) = (word(timer.next), word(timer.last));
        let manager = match timer.scope {
            HostTimerScope::User => "The user's systemd",
            HostTimerScope::System => "The system's systemd",
        };
        let ask = Ask::Reveal {
            what: "service".into(),
            id: timer.service.clone(),
            node: Some(NodeId(node.to_string())),
            part: None,
            beside: false,
        };
        let host = self.host.clone();
        let service = div()
            .id(SharedString::from(format!(
                "timer-service-{}",
                timer.service
            )))
            .cursor_pointer()
            .hover(|d| d.underline())
            .tooltip(kit::tip("Show it in Host"))
            .child(timer.service.clone())
            .on_click(move |_, _, cx| {
                let _ = host.ask(ask.clone(), cx);
            });
        let triggers = div()
            .flex()
            .flex_col()
            .children(timer.triggers.iter().map(|tr| div().child(tr.clone())));
        let lines = lines
            .child(pane::line(t, "Starts", service))
            .child(pane::line(t, "Run by", div().child(manager)))
            .child(pane::line(t, "Triggers", triggers))
            .child(pane::line(
                t,
                "Next",
                div()
                    .debug_selector(move || format!("timer-next-{next}"))
                    .child(when(timer.next)),
            ))
            .child(pane::line(
                t,
                "Last",
                div()
                    .debug_selector(move || format!("timer-last-{last}"))
                    .child(
                        match timer
                            .last
                            .and_then(|ms| Timestamp::from_millisecond(ms as i64).ok())
                        {
                            Some(last) => {
                                format!(
                                    "{} ({})",
                                    form::when(Some(last)),
                                    form::ago(last, Timestamp::now())
                                )
                            }
                            None => "Not since the machine started".into(),
                        },
                    ),
            ));
        // Newest first: each frequent day's counts above the times it
        // lists (its failures, the running one and its newest).
        let mut rows: Vec<(Timestamp, AnyElement)> = ops
            .occurrences
            .iter()
            .filter(|o| &o.key == key && o.state != State::Coming)
            .map(|o| {
                let row = time_row(t, form::when(Some(o.start)), o.state, o.words.clone());
                (o.start, row.into_any_element())
            })
            .collect();
        rows.extend(
            ops.bands
                .iter()
                .filter(|b| &b.key == key && b.done + b.failed > 0)
                .map(|b| (b.until, day_counts(t, b).into_any_element())),
        );
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let times: Vec<AnyElement> = rows.into_iter().map(|(_, row)| row).collect();
        let empty = match &timer.journal_error {
            Some(_) => "What it did could not be read.",
            None => "Nothing yet this week.",
        };
        div()
            .flex()
            .flex_col()
            .gap(px(size::SECTION_GAP))
            .child(lines)
            .when_some(timer.journal_error.clone(), |d, e| {
                d.child(
                    div()
                        .whitespace_normal()
                        .text_color(t.text2)
                        .child(format!("Its past could not be read from the journal: {e}")),
                )
            })
            .when(
                !timer.description.is_empty() || !timer.commands.is_empty(),
                |d| {
                    // Its description, and the command lines its service
                    // runs, as systemd gives them.
                    let commands = timer.commands.iter().enumerate().map(|(i, c)| {
                        div()
                            .debug_selector(move || format!("timer-command-{i}"))
                            .whitespace_normal()
                            .text_color(t.text2)
                            .child(c.clone())
                    });
                    d.child(
                        pane::section(t, "What it does")
                            .when(!timer.description.is_empty(), |s| {
                                s.child(div().whitespace_normal().child(timer.description.clone()))
                            })
                            .children(commands),
                    )
                },
            )
            .child(history(t, "This week, newest first", empty, times))
    }

    /// The prompt's sessions, each a link that shows it in Terminal; one
    /// not running, or running as another session than the prompt was made
    /// for, is said so.
    fn sends_to(&self, t: &Theme, node: &str, prompt: &ScheduledPrompt, cx: &App) -> Div {
        let mut out = div().flex().flex_wrap().gap(px(size::HEAD_GAP));
        // A node that lists no session at all may only not have been heard
        // yet: then nothing is said of any.
        let running = self.sessions_on(node, cx);
        for target in &prompt.targets {
            let now = running.iter().find(|s| s.target() == *target);
            // Whether a session of the name is the prompt's, the node says:
            // only it knows when tmux restarted, after which the session
            // that has the name is the one the next send goes to.
            let trouble = match now {
                _ if running.is_empty() => None,
                None => Some(("not running", "No session of this name is running")),
                Some(_) if prompt.replaced.contains(&target.label()) => Some((
                    "another session",
                    "The session this prompt was made for was closed or renamed, and another \
                     has its name now. Edit and save the prompt to send to it.",
                )),
                _ => None,
            };
            let ask = Ask::Reveal {
                what: "session".into(),
                id: target.session_name.clone(),
                node: Some(NodeId(node.to_string())),
                part: None,
                beside: false,
            };
            let host = self.host.clone();
            out = out.child(
                div()
                    .id(SharedString::from(format!(
                        "sends-to-{}",
                        target_key(target)
                    )))
                    .cursor_pointer()
                    .text_color(t.text)
                    .hover(|d| d.underline())
                    .child(match trouble {
                        Some((said, _)) => format!("{} ({said})", target_name(target)),
                        None => target_name(target),
                    })
                    .map(|d| match trouble {
                        Some((_, tip)) => d.text_color(t.error).tooltip(kit::tip(tip)),
                        None => d.tooltip(kit::tip("Show it in Terminal")),
                    })
                    .on_click(move |_, _, cx| {
                        let _ = host.ask(ask.clone(), cx);
                    }),
            );
        }
        out
    }
}

/// One time it happened: when, and what it came to in its state's colour.
fn time_row(t: &Theme, when: String, state: State, words: String) -> Div {
    pane::table_row(
        t,
        &TIMES,
        vec![
            div()
                .flex()
                .items_center()
                .gap(px(size::HEAD_GAP))
                .child(kit::state_dot(state_colour(t, state)))
                .child(pane::cell(when))
                .into_any_element(),
            div()
                .min_w_0()
                .py(px(size::LABEL_BOTTOM))
                .whitespace_normal()
                .text_color(match state {
                    State::Failed => t.error,
                    _ => t.text2,
                })
                .child(words)
                .into_any_element(),
        ],
    )
}

/// A frequent day's line in a timer's history: its day and how its times
/// went, saying where only the newest failures are listed below it.
fn day_counts(t: &Theme, band: &Band) -> Div {
    let mut words = vec![];
    if band.done > 0 {
        words.push(format!("{} done", band.done));
    }
    if band.failed > 0 {
        words.push(format!("{} failed", band.failed));
    }
    let mut words = words.join(" · ");
    if band.failed > band.failures_listed {
        words.push_str(&format!(", the newest {} listed", band.failures_listed));
    }
    let state = if band.failed > 0 {
        State::Failed
    } else {
        State::Done
    };
    let selector = format!(
        "timer-day-{}-done-{}-failed-{}-listed",
        band.done, band.failed, band.failures_listed
    );
    let day = band.from.to_zoned(local()).strftime("%b %-d, all day");
    time_row(t, day.to_string(), state, words).debug_selector(move || selector)
}

/// An operation's times, newest first, or why there are none.
fn history(t: &Theme, title: &str, empty: &str, rows: Vec<AnyElement>) -> Div {
    let section = pane::section(t, title.to_string());
    if rows.is_empty() {
        section.child(div().text_color(t.dim).child(empty.to_string()))
    } else {
        section.child(pane::table(t, &TIMES, rows))
    }
}

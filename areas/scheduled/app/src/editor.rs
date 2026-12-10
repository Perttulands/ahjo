//! The editor: a prompt written, sent to and timed, in a popup beside
//! the slot pressed on the week (a new one) or beside Edit (an existing
//! one). The same editor for both: a time with Once or the days of the
//! week it goes on (Daily, Weekdays and Weekly as the days pressed), and
//! Every, Monthly and Cron behind its "⋯".

use ahjo_app_kit::popup::{self, OpensPopup};
use ahjo_app_kit::theme::{Theme, size, theme};
use ahjo_app_kit::widgets::kit::{self, Kind};
use ahjo_scheduled_contract::Target;
use gpui::{AnyElement, Context, Div, MouseButton, SharedString, Window, div, prelude::*, px};

use ahjo_app_kit::menu::MenuRow;
use ahjo_app_kit::widgets::finder::Choice;

use crate::form::{self, Mode, PromptForm, ScheduleForm, WEEKDAYS};
use crate::page::ScheduledPage;
use crate::tokens::*;

impl ScheduledPage {
    /// The editor's content, while a form is open: what to say, to whom,
    /// and when, then the schedule read back beside the verb. No title:
    /// it stands beside the time it was opened from.
    pub(crate) fn editor(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some(form) = self.state.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.state.busy;
        let body = div()
            .p(px(size::PAD))
            .flex()
            .flex_col()
            .gap(px(EDITOR_GAP))
            .child(
                div()
                    .debug_selector(|| "scheduled-prompt".into())
                    .child(self.fields.prompt.clone()),
            )
            .child(self.targets(&t, &form, cx))
            .child(self.when(&t, &form.schedule, cx));
        let verb = if form.id.is_some() {
            "Save"
        } else if form.copy_of.is_some() {
            "Save copy"
        } else {
            "Schedule"
        };
        let footer = div()
            .mx(px(size::PAD))
            .py(px(size::PAD))
            .border_t_1()
            .border_color(t.divider)
            .flex()
            .items_center()
            .gap(px(size::PAD))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(self.read_back(&t, &form)),
            )
            .child(
                kit::button(&t, "form-save", verb, Kind::Primary)
                    .debug_selector(|| "form-save".into())
                    .tooltip(kit::tip("Ctrl+Enter"))
                    .when(busy, |b| b.opacity(BUSY))
                    .on_click(cx.listener(|page, _, _, cx| {
                        if !page.state.busy {
                            page.save(cx)
                        }
                    })),
            );
        popup::form("scheduled-form-fields", body, footer)
            .debug_selector(|| "scheduled-form".into())
            .w(px(EDITOR_W))
            .text_color(t.text)
            .into_any_element()
    }

    /// The footer's words: what went wrong or what the page has to say,
    /// else the schedule in words, else what it still needs.
    fn read_back(&self, t: &Theme, form: &PromptForm) -> Div {
        let line = |text: String, colour| {
            let selector = format!("scheduled-banner-{text}");
            div()
                .debug_selector(move || selector)
                .text_color(colour)
                .child(text)
        };
        if let Some(e) = &self.state.error {
            return line(e.clone(), t.error);
        }
        if let Some(n) = &self.state.notice {
            return line(n.clone(), t.text2);
        }
        match form.schedule.error() {
            Some(why) => line(why.to_string(), t.error),
            None => line(form::describe(&form.schedule.schedule()), t.text),
        }
    }

    /// Who it goes to: the sessions chosen, each let go by its ×, then the
    /// finder over every session it may go to. A prompt's sessions are on
    /// one node, so an edited prompt offers only its own.
    pub(crate) fn targets(&self, t: &Theme, form: &PromptForm, cx: &mut Context<Self>) -> Div {
        let nodes: Vec<_> = self
            .host
            .nodes(cx)
            .into_iter()
            .filter(|n| form.id.is_none() || n.id.as_str() == form.node)
            .map(|n| {
                let sessions = self.sessions_on(n.id.as_str(), cx);
                (n, sessions)
            })
            .collect();
        let several = nodes.len() > 1;
        let mut choices = vec![];
        let mut running = vec![];
        for (node, sessions) in &nodes {
            let id = node.id.as_str();
            for s in sessions {
                let target = s.target();
                running.push((id.to_string(), target.clone()));
                choices.push(Choice {
                    id: choice_id(id, &target).into(),
                    label: target_name(&target),
                    detail: several.then(|| node.device.clone()),
                    ..Choice::default()
                });
            }
        }
        let chosen: Vec<SharedString> = form
            .targets
            .iter()
            .map(|target| choice_id(&form.node, target).into())
            .collect();
        self.fields
            .send_to
            .update(cx, |f, _| f.offer(None, choices, vec![], chosen));
        let mut picked = div().flex().flex_wrap().items_center().gap(px(TOGGLE_GAP));
        for target in &form.targets {
            let live = running.iter().any(|(n, r)| *n == form.node && r == target);
            let key = target_key(target);
            let (node, session) = (form.node.clone(), target.clone());
            picked = picked.child(
                div()
                    .debug_selector({
                        let s = format!("chosen-{key}");
                        move || s
                    })
                    .h(px(CHIP_H))
                    .pl(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .rounded(px(size::RADIUS))
                    .bg(t.raised)
                    .when(!live, |d| d.text_color(t.dim))
                    .child(target_name(target))
                    .when(!live, |d| {
                        d.child(
                            div()
                                .text_size(px(size::SMALL))
                                .pl(px(4.))
                                .child("not running now"),
                        )
                    })
                    .child(
                        kit::cross(t, format!("let-go-{key}"))
                            .debug_selector({
                                let s = format!("let-go-{key}");
                                move || s
                            })
                            .on_click(
                                cx.listener(move |page, _, _, cx| page.pick(&node, &session, cx)),
                            ),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(TOGGLE_GAP))
            .when(!form.targets.is_empty(), |d| d.child(picked))
            .child(
                div()
                    .debug_selector(|| "scheduled-send-to".into())
                    .child(self.fields.send_to.clone()),
            )
    }

    /// When: the time, Once or the days of the week it goes on, the rarer
    /// cadences behind the "⋯", and the zone, said quietly, changed from
    /// its menu.
    pub(crate) fn when(&self, t: &Theme, s: &ScheduleForm, cx: &mut Context<Self>) -> Div {
        let fields = &self.fields;
        // In a narrow window the days go on under the time; the "⋯" and
        // the zone stay at the right.
        let mut row = div()
            .flex_1()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(TOGGLE_GAP));
        let time = || {
            div()
                .debug_selector(|| "scheduled-time".into())
                .flex_none()
                .w(px(TIME_FIELD))
                .child(fields.time.clone())
        };
        match s.mode {
            Mode::Once | Mode::Daily | Mode::Weekdays | Mode::Weekly => {
                row = row.child(time()).child(
                    toggle(t, "mode-Once".into(), "Once", s.mode == Mode::Once)
                        .debug_selector(|| "mode-Once".into())
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.state.change(|f| f.schedule.mode = Mode::Once);
                            cx.notify();
                        })),
                );
                let pressed = s.days();
                let mut days = div().flex().items_center().gap(px(DAY_GAP));
                for (value, short, long) in WEEKDAYS {
                    let letter = &short[..1];
                    let selector = format!("day-{short}");
                    days = days.child(
                        toggle(t, selector.clone(), letter, pressed.contains(&value))
                            .debug_selector(move || selector)
                            .w(px(DAY_W))
                            .px(px(0.))
                            .tooltip(kit::tip(long))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.state.change(|f| f.schedule.press_day(value));
                                cx.notify();
                            })),
                    );
                }
                row = row.child(days);
            }
            Mode::Every => {
                row = row
                    .child("Every")
                    .child(div().w(px(SHORT_FIELD)).child(fields.every.clone()))
                    .child(unit(t, "minutes", false, s.every_hours, cx))
                    .child(unit(t, "hours", true, s.every_hours, cx));
            }
            Mode::Monthly => {
                row = row
                    .child(time())
                    .child("on day")
                    .child(div().w(px(SHORT_FIELD)).child(fields.day.clone()));
            }
            Mode::Cron => {
                row = row.child(
                    div()
                        .debug_selector(|| "scheduled-cron".into())
                        .flex_1()
                        .child(fields.cron.clone()),
                );
            }
        }
        let mode = s.mode;
        let mut rest = div().flex_none().flex().items_center().gap(px(TOGGLE_GAP));
        rest = rest.child(
            kit::button(t, "scheduled-more", "⋯", Kind::Quiet)
                .debug_selector(|| "scheduled-more".into())
                .tooltip(kit::tip("Every, Monthly, Cron"))
                .on_popup(MouseButton::Left, {
                    let me = cx.entity().downgrade();
                    move |spot, _, cx| {
                        let _ = me.update(cx, |page, cx| {
                            let rows = cadences(page, mode, cx);
                            page.host.menu_on(rows, spot, cx);
                        });
                    }
                }),
        );
        // "Every" counts minutes, which no zone changes.
        if s.mode != Mode::Every {
            let zone = s.timezone.clone();
            rest = rest.child(
                kit::button(t, "scheduled-zone", zone_short(&zone), Kind::Quiet)
                    .debug_selector(|| "scheduled-zone".into())
                    .tooltip(kit::tip(zone))
                    .on_popup(MouseButton::Left, {
                        let me = cx.entity().downgrade();
                        move |spot, _, cx| {
                            let _ = me.update(cx, |page, cx| {
                                let rows = zones(page, cx);
                                page.host.menu_on(rows, spot, cx);
                            });
                        }
                    }),
            );
        }
        div()
            .flex()
            .items_center()
            .gap(px(TOGGLE_GAP))
            .child(row)
            .child(rest)
    }
}

/// The "⋯" menu: back to Once and the days, or Every, Monthly or Cron.
fn cadences(page: &ScheduledPage, now: Mode, cx: &mut Context<ScheduledPage>) -> Vec<MenuRow> {
    let me = cx.entity().downgrade();
    let row = |label: &str, mode: Mode, on: bool| {
        let me = me.clone();
        let mut row = MenuRow::new(label, move |_, cx| {
            let _ = me.update(cx, |p, cx| {
                p.state.change(|f| f.schedule.mode = mode);
                cx.notify();
            });
        });
        row.checked = on;
        row
    };
    let _ = page;
    let days = matches!(
        now,
        Mode::Once | Mode::Daily | Mode::Weekdays | Mode::Weekly
    );
    vec![
        row("Once or on days", Mode::Once, days),
        row("Every…", Mode::Every, now == Mode::Every),
        row("Monthly", Mode::Monthly, now == Mode::Monthly),
        row("Cron", Mode::Cron, now == Mode::Cron),
    ]
}

/// The zone's menu: this computer's, the prompt's own, and UTC.
fn zones(page: &ScheduledPage, cx: &mut Context<ScheduledPage>) -> Vec<MenuRow> {
    let me = cx.entity().downgrade();
    let now = page
        .state
        .form
        .as_ref()
        .map(|f| f.schedule.timezone.clone())
        .unwrap_or_default();
    let mut names = vec![form::local_zone()];
    for z in [now.clone(), "UTC".into()] {
        if !z.is_empty() && !names.contains(&z) {
            names.push(z);
        }
    }
    names
        .into_iter()
        .map(|z| {
            let me = me.clone();
            let on = z == now;
            let short = zone_short(&z);
            let label = if short == z {
                z.clone()
            } else {
                format!("{z} ({short})")
            };
            let mut row = MenuRow::new(label, {
                let z = z.clone();
                move |_, cx| {
                    let _ = me.update(cx, |p, cx| {
                        p.state.change(|f| f.schedule.timezone = z.clone());
                        cx.notify();
                    });
                }
            });
            row.checked = on;
            row
        })
        .collect()
}

/// A zone as a clock says it now (EET, UTC), else its name.
fn zone_short(name: &str) -> String {
    match ahjo_core::zone::named(name) {
        Some(zone) => {
            let now = jiff::Timestamp::now().to_zoned(zone);
            let short = now.strftime("%Z").to_string();
            // A zone with no letters of its own is said by its offset.
            if short.starts_with('+') || short.starts_with('-') {
                format!("UTC{short}")
            } else {
                short
            }
        }
        None => name.to_string(),
    }
}

/// The finder's id for a session on a node.
fn choice_id(node: &str, target: &Target) -> String {
    format!("{node}|{}", target_key(target))
}

/// The node and session a finder's id names.
pub(crate) fn target_of(id: &str) -> Option<(String, Target)> {
    let (node, key) = id.split_once('|')?;
    let (user, name) = key.split_once(':')?;
    Some((
        node.to_string(),
        Target {
            session_name: name.to_string(),
            unix_user: user.to_string(),
        },
    ))
}

pub(crate) fn target_key(t: &Target) -> String {
    format!("{}:{}", t.unix_user, t.session_name)
}

/// A session's name, with its user's when it is not the node's own.
pub(crate) fn target_name(t: &Target) -> String {
    if t.unix_user.is_empty() {
        t.session_name.clone()
    } else {
        format!("{}:{}", t.unix_user, t.session_name)
    }
}

/// A choice pressed or not: a mode, a session, a weekday, a zone, a unit.
/// Pressed is filled, as every chosen option in the app is.
fn toggle(t: &Theme, id: String, label: &str, on: bool) -> gpui::Stateful<Div> {
    kit::option(t, SharedString::from(id), label.to_string(), on)
}

fn unit(
    t: &Theme,
    label: &'static str,
    hours: bool,
    now_hours: bool,
    cx: &mut Context<ScheduledPage>,
) -> gpui::Stateful<Div> {
    toggle(t, format!("unit-{label}"), label, hours == now_hours).on_click(cx.listener(
        move |page, _, _, cx| {
            page.state.change(|f| f.schedule.every_hours = hours);
            cx.notify();
        },
    ))
}

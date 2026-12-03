//! The editor: a prompt written, sent to and timed, in a popup beside
//! the slot pressed on the week (a new one) or beside Edit (an existing
//! one). The same editor for both: its presets (Once, Daily, Weekdays,
//! Weekly, Monthly, Every) and Cron for anything else.

use ahjo_app_kit::popup;
use ahjo_app_kit::theme::{Theme, size, theme};
use ahjo_app_kit::widgets::kit::{self, Kind};
use ahjo_app_kit::widgets::pane;
use ahjo_scheduled_contract::Target;
use gpui::{AnyElement, Context, Div, SharedString, Window, div, prelude::*, px};

use crate::form::{self, MODES, Mode, PromptForm, ScheduleForm, WEEKDAYS};
use crate::page::ScheduledPage;
use crate::tokens::*;

impl ScheduledPage {
    /// The editor's content, while a form is open.
    pub(crate) fn editor(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some(form) = self.state.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.state.busy;
        let fields = &self.fields;
        let title = match form
            .id
            .as_deref()
            .and_then(|id| self.state.prompt(&form.node, id))
        {
            Some(prompt) => format!("Edit {}", prompt.name),
            None if form.id.is_some() => "Edit prompt".to_string(),
            None if form.copy_of.is_some() => "Duplicate prompt".to_string(),
            None => "New prompt".to_string(),
        };
        let body = div()
            .p(px(size::PAD))
            .flex()
            .flex_col()
            .gap(px(size::SECTION_GAP))
            .child(pane::title(&t, title))
            .children(self.notices(&t))
            .child(
                pane::section(&t, "Prompt").child(
                    div()
                        .debug_selector(|| "scheduled-prompt".into())
                        .child(fields.prompt.clone()),
                ),
            )
            .child(pane::section(&t, "Send to").child(self.targets(&t, &form, cx)))
            .child(pane::section(&t, "When").child(self.when(&t, &form.schedule, cx)))
            .child(pane::section(&t, "Name").child(fields.name.clone()));
        let actions = div()
            .p(px(size::PAD))
            .flex()
            .justify_end()
            .gap(px(TOGGLE_GAP))
            .child(
                kit::button(&t, "form-cancel", "Cancel", Kind::Plain)
                    .debug_selector(|| "form-cancel".into())
                    .tooltip(kit::tip("Esc"))
                    .on_click(cx.listener(|page, _, _, cx| page.close_editor(cx))),
            )
            .child(
                kit::button(
                    &t,
                    "form-save",
                    if form.id.is_some() { "Save" } else { "Create" },
                    Kind::Primary,
                )
                .debug_selector(|| "form-save".into())
                .tooltip(kit::tip("Ctrl+Enter"))
                .when(busy, |b| b.opacity(BUSY))
                .on_click(cx.listener(|page, _, _, cx| {
                    if !page.state.busy {
                        page.save(cx)
                    }
                })),
            );
        popup::form("scheduled-form-fields", body, actions)
            .debug_selector(|| "scheduled-form".into())
            .w(px(EDITOR_W))
            .text_color(t.text)
            .into_any_element()
    }

    /// The sessions a prompt may send to, each pressed or not; a prompt's
    /// sessions are all on one node, so an edited prompt offers its own.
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
            .filter(|(n, s)| !s.is_empty() || n.id.as_str() == form.node)
            .collect();
        let several = nodes.len() > 1;
        let mut out = div().flex().flex_col().gap(px(size::HEAD_GAP));
        for (node, sessions) in nodes {
            let id = node.id.as_str();
            let mut row = div().flex().flex_wrap().gap(px(TOGGLE_GAP));
            let mut offered: Vec<Target> = sessions.iter().map(|s| s.target()).collect();
            // A chosen session that is not running now stays on show.
            if form.node == id {
                for chosen in &form.targets {
                    if !offered.contains(chosen) {
                        offered.push(chosen.clone());
                    }
                }
            }
            if offered.is_empty() {
                row = row.child(div().text_color(t.dim).child("No session is running."));
            }
            for target in offered {
                let running = sessions.iter().any(|s| s.target() == target);
                let on = form.node == id && form.targets.contains(&target);
                let selector = format!("pick-{id}-{}", target_key(&target));
                let chosen = format!("chosen-{}", target_key(&target));
                let (at, session) = (id.to_string(), target.clone());
                row = row.child(
                    toggle(t, selector.clone(), "", on)
                        .debug_selector(move || selector)
                        .when(!running, |b| b.tooltip(kit::tip("Not running now")))
                        .child(
                            div()
                                .when(on, |d| d.debug_selector(move || chosen))
                                .when(!running && !on, |d| d.text_color(t.dim))
                                .child(target_name(&target)),
                        )
                        .on_click(cx.listener(move |page, _, _, cx| page.pick(&at, &session, cx))),
                );
            }
            out = out.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(TOGGLE_GAP))
                    .when(several, |d| {
                        d.child(kit::device_label(t, &node.device, &node.environment))
                    })
                    .child(row),
            );
        }
        out
    }

    pub(crate) fn when(&self, t: &Theme, s: &ScheduleForm, cx: &mut Context<Self>) -> Div {
        let fields = &self.fields;
        let mut modes = div().flex().flex_wrap().gap(px(TOGGLE_GAP));
        for (mode, label) in MODES {
            let selector = format!("mode-{label}");
            modes = modes.child(
                toggle(t, selector.clone(), label, s.mode == mode)
                    .debug_selector(move || selector)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.state.change(|f| f.schedule.mode = mode);
                        cx.notify();
                    })),
            );
        }
        let mut out = div().flex().flex_col().gap(px(size::HEAD_GAP)).child(modes);
        let measure = match s.mode {
            Mode::Every => div()
                .flex()
                .items_center()
                .gap(px(TOGGLE_GAP))
                .child("Every")
                .child(div().w(px(SHORT_FIELD)).child(fields.every.clone()))
                .child(unit(t, "minutes", false, s.every_hours, cx))
                .child(unit(t, "hours", true, s.every_hours, cx)),
            Mode::Once => div()
                .flex()
                .items_center()
                .gap(px(TOGGLE_GAP))
                .child("On")
                .child(div().w(px(DATE_FIELD)).child(fields.date.clone()))
                .child("at")
                .child(div().w(px(SHORT_FIELD)).child(fields.time.clone())),
            Mode::Daily | Mode::Weekdays | Mode::Weekly => div()
                .flex()
                .items_center()
                .gap(px(TOGGLE_GAP))
                .child("At")
                .child(div().w(px(SHORT_FIELD)).child(fields.time.clone())),
            Mode::Monthly => div()
                .flex()
                .items_center()
                .gap(px(TOGGLE_GAP))
                .child("On day")
                .child(div().w(px(SHORT_FIELD)).child(fields.day.clone()))
                .child("at")
                .child(div().w(px(SHORT_FIELD)).child(fields.time.clone())),
            Mode::Cron => div().child(
                div()
                    .debug_selector(|| "scheduled-cron".into())
                    .w(px(CRON_FIELD))
                    .child(fields.cron.clone()),
            ),
        };
        out = out.child(measure);
        if s.mode == Mode::Weekly {
            let mut days = div().flex().flex_wrap().gap(px(TOGGLE_GAP));
            for (value, short, _) in WEEKDAYS {
                let on = s.weekdays.contains(&value);
                days = days.child(
                    toggle(t, format!("day-{short}"), short, on)
                        .min_w(px(DAY_W))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.state.change(|f| {
                                let w = &mut f.schedule.weekdays;
                                match w.iter().position(|d| *d == value) {
                                    Some(i) => {
                                        w.remove(i);
                                    }
                                    None => w.push(value),
                                }
                            });
                            cx.notify();
                        })),
                );
            }
            out = out.child(days);
        }
        // "Every" counts minutes, which no zone changes.
        if s.mode == Mode::Every {
            return match s.error() {
                Some(why) => out.child(div().text_color(t.error).child(why)),
                None => out.child(div().text_color(t.dim).child(form::describe(&s.schedule()))),
            };
        }
        // The zone is said only to be changed: this computer's, the prompt's,
        // or UTC.
        let local = form::local_zone();
        let mut zones: Vec<String> = vec![local.clone()];
        for z in [s.timezone.clone(), "UTC".into()] {
            if !z.is_empty() && !zones.contains(&z) {
                zones.push(z);
            }
        }
        let mut zone_row = div().flex().flex_wrap().gap(px(TOGGLE_GAP));
        for z in zones {
            let on = s.timezone == z;
            zone_row = zone_row.child(toggle(t, format!("zone-{z}"), &z, on).on_click(
                cx.listener(move |page, _, _, cx| {
                    page.state.change(|f| f.schedule.timezone = z.clone());
                    cx.notify();
                }),
            ));
        }
        out = out.child(zone_row);
        match s.error() {
            Some(why) => out.child(div().text_color(t.error).child(why)),
            None => out.child(div().text_color(t.dim).child(form::describe(&s.schedule()))),
        }
    }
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

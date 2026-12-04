//! The page: what it reads from each node (prompts, timers), the
//! week it shows, what the editor changes, and the requests that save, act
//! and delete. Drawing is in [`crate::view`], the inspector in
//! [`crate::inspector`], the editor in [`crate::editor`].

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use ahjo_app_kit::hub::now_ms;
use ahjo_app_kit::link::client::LinkState;
use ahjo_app_kit::popup::{self, Outside, Popup, PopupId, Spot};
use ahjo_app_kit::widgets::calendar::{Calendar, Days};
use ahjo_app_kit::widgets::field::{self, FieldEvent, TextField};
use ahjo_app_kit::widgets::finder::{Finder, FinderEvent};
use ahjo_app_kit::{Host, Page};
use ahjo_core::NodeId;
use ahjo_core::TypedCommand;
use ahjo_host_contract::HostTimer;
use ahjo_host_contract::commands::TimerList;
use ahjo_scheduled_contract::commands::{
    ListedPrompt, ScheduledDelete, ScheduledList, ScheduledPause, ScheduledPromptResult,
    ScheduledResume, ScheduledSend,
};
use ahjo_scheduled_contract::{CHANGED, ScheduledPrompt, SendEntry, Target, WATCH};
use ahjo_terminals_contract::SessionList;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Subscription, Task,
    Window,
};
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};

use crate::form::{Mode, PromptForm, Save, ScheduleForm, describe};
use crate::inspector::Inspector;
use crate::ops::{Kind, OperationKey, Ops, Read};
use crate::state::{Reading, Scheduled};
use ahjo_scheduled_contract::USER;

/// How often now moves on the calendar and the countdowns with it, while
/// the page is shown in the active window.
pub const TICK: Duration = Duration::from_secs(30);
/// How long after a timer's next start it is read again: systemd's next
/// already holds its randomized delay, so this is only the moment the
/// journal takes to record the start.
pub const GRACE: Duration = Duration::from_secs(10);
/// A press on the week means a slot of this many minutes.
pub(crate) const STEP: u32 = 30;

thread_local! {
    static ANSWERS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many answers to its reads of prompts and timers the page has had on
/// this thread, taken or dropped as late: a test waits on it to know an
/// answer has come.
pub fn read_answer_count() -> u64 {
    ANSWERS.with(|a| a.get())
}

/// The page's text fields.
pub(crate) struct Fields {
    pub prompt: Entity<TextField>,
    /// Who the prompt goes to: the kit's finder over the sessions.
    pub send_to: Entity<Finder>,
    pub every: Entity<TextField>,
    pub time: Entity<TextField>,
    pub date: Entity<TextField>,
    pub day: Entity<TextField>,
    pub cron: Entity<TextField>,
    /// The page's search, over every operation's name, who and what.
    pub search: Entity<TextField>,
}

#[derive(Clone, Copy)]
enum Field {
    Prompt,
    Every,
    Time,
    Date,
    Day,
    Cron,
}

/// How the page shows its week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The days side by side, each its hours.
    Week,
    /// The days one under another, each its times as a list.
    Agenda,
}

/// A session a prompt may send to, as a node's terminals list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    /// The server's id for it (tmux's `$3`): what a prompt's target was
    /// chosen as.
    pub id: String,
    pub name: String,
    pub user: Option<String>,
}

impl Session {
    pub fn target(&self) -> Target {
        Target {
            session_name: self.name.clone(),
            unix_user: self.user.clone().unwrap_or_default(),
        }
    }
}

pub struct ScheduledPage {
    pub(crate) host: Host,
    pub(crate) state: Scheduled,
    pub(crate) fields: Fields,
    /// The sessions the Sessions page hears, across nodes.
    sessions: Option<Entity<SessionList>>,
    /// The page is on show.
    shown: bool,
    /// The clock that moves now, while the page is shown in the active
    /// window; dropped, it stops.
    tick: Option<Task<()>>,
    /// The window coming forward or going back starts or stops the clock.
    _activation: Subscription,
    /// The keyboard's place while no form is open: the page's keys.
    pub(crate) focus: FocusHandle,
    /// Itself, for its keys as the keys panel runs them.
    pub(crate) me: gpui::WeakEntity<Self>,
    pub(crate) look: Look,
    /// The Monday of the week shown.
    pub(crate) first: Date,
    /// The kinds shown; the rest are filtered out.
    pub(crate) kinds: Vec<Kind>,
    /// The operation the inspector shows.
    pub(crate) chosen: Option<OperationKey>,
    pub(crate) calendar: Calendar,
    /// What the head had no room for, as last drawn.
    pub(crate) head_fold: ahjo_app_kit::widgets::pane::Fold<crate::view::HeadAct>,
    /// Counts the moves asked, so only the latest one's answer is shown.
    moves_asked: u64,
    /// The editor's popup while it is open, and the slot it was opened
    /// from, drawn held on the week.
    pub(crate) editor: Option<PopupId>,
    pub(crate) held: Option<Zoned>,
    pub(crate) inspector: Option<Entity<Inspector>>,
    /// Each node's timers for the week shown.
    pub(crate) timers: BTreeMap<String, Reading<Vec<HostTimer>>>,
    /// Each node's latest timer start that has passed and was read again
    /// for: a start still listed as passed is not read for twice.
    timers_reread: BTreeMap<String, u64>,
    /// Every operation in the week shown, gathered from what was read when
    /// it, the week or now changed; views draw from it.
    pub(crate) ops: Rc<Ops>,
}

impl Page for ScheduledPage {
    const ID: &'static str = crate::NAME;
    const TITLE: &'static str = "Operations";
    /// The Scheduled page's key, kept: the hand already knows it.
    const F_KEY: Option<u8> = Some(6);
    const AREA: Option<&'static str> = Some(crate::NAME);
    const KINDS: ahjo_core::frame::Kinds = &[CHANGED..=CHANGED];
    const CHANNELS: &'static [u8] = &[WATCH];

    /// The form while a prompt is written, else the list.
    fn focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(match self.state.form {
            Some(_) => self.fields.prompt.focus_handle(cx),
            None => self.focus.clone(),
        })
    }

    fn frame(&mut self, node: &NodeId, _: u8, _: &[u8], _: &mut Window, cx: &mut Context<Self>) {
        if self.shown {
            self.read(node.as_str(), cx);
        }
    }

    /// A node that came into reach while the page shows is read at once;
    /// one that came while it was behind is read when it comes forward.
    /// A node out of reach (lost, refused, connecting, or no longer
    /// followed) shows nothing as current: its prompts and timers are
    /// forgotten, and answers already on their way are dropped.
    fn link(
        &mut self,
        node: &NodeId,
        state: Option<LinkState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if state != Some(LinkState::Open) {
            self.forget(node.as_str(), cx);
            return;
        }
        if self.shown {
            self.read(node.as_str(), cx);
            self.read_others(node.as_str(), cx);
        }
    }

    fn shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = shown;
        if shown {
            self.read_all(cx);
        }
        self.clock(window.is_window_active(), cx);
    }

    /// The page's keys, so the keys panel lists them.
    fn chords(&self, _: &App) -> Vec<ahjo_app_kit::chords::Chord> {
        use ahjo_app_kit::chords::Chord;
        let me = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let me = self.me.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |page, cx| f(page, window, cx));
            }
        };
        vec![
            Chord::on_page(
                "N",
                "New scheduled prompt",
                me(|p, w, cx| p.new_prompt(w, cx)),
            ),
            Chord::on_page("T", "This week", me(|p, _, cx| p.today(cx))),
            Chord::on_page(
                "Left",
                "The week before",
                me(|p, _, cx| p.step_week(-1, cx)),
            ),
            Chord::on_page("Right", "The week after", me(|p, _, cx| p.step_week(1, cx))),
            Chord::on_page("A", "Week or agenda", me(|p, _, cx| p.flip_look(cx))),
        ]
    }
}

impl ScheduledPage {
    pub fn new(host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let send_to = {
            let finder = cx.new(|cx| {
                Finder::new("send-to", "to which session?", cx)
                    .several()
                    .typed_only()
                    .rows(6)
            });
            cx.subscribe_in(&finder, window, |page, finder, ev, window, cx| {
                page.sent_to(finder, ev, window, cx)
            })
            .detach();
            let query = finder.read(cx).query.clone();
            // Ctrl+Enter saves from here too, as from every field.
            cx.subscribe(&query, |page, _, ev: &FieldEvent, cx| {
                if *ev == FieldEvent::SubmitAlt && !page.state.busy {
                    page.save(cx);
                }
            })
            .detach();
            finder
        };
        let mut make = |which: Field, placeholder: &str, prose: bool| {
            let f = cx.new(|cx| {
                let f = TextField::new(cx, placeholder);
                if prose { f.prose() } else { f }
            });
            cx.subscribe_in(&f, window, move |page, f, ev, window, cx| match ev {
                FieldEvent::Changed => {
                    let text = f.read(cx).text.clone();
                    page.state.change(|form| match which {
                        Field::Prompt => form.prompt = text,
                        Field::Every => form.schedule.every_value = text,
                        Field::Time => form.schedule.time = text,
                        Field::Date => form.schedule.date = text,
                        Field::Day => form.schedule.day_of_month = text.trim().parse().unwrap_or(0),
                        Field::Cron => form.schedule.cron = text,
                    });
                    cx.notify();
                }
                // Ctrl+Enter saves from any field; Enter does from the
                // one-line ones.
                FieldEvent::SubmitAlt | FieldEvent::Submit => {
                    if !page.state.busy {
                        page.save(cx)
                    }
                }
                FieldEvent::Tab => page.next_field(which, window, cx),
                _ => {}
            })
            .detach();
            f
        };
        let fields = Fields {
            prompt: make(Field::Prompt, "What should they be told?", true),
            send_to,
            every: make(Field::Every, "30", false),
            time: make(Field::Time, "HH:MM", false),
            date: make(Field::Date, "YYYY-MM-DD", false),
            day: make(Field::Day, "1", false),
            cron: make(Field::Cron, "minute hour day month weekday", false),
            search: cx.new(|cx| TextField::new(cx, "Search")),
        };
        cx.observe(&fields.search, |_, _, cx| cx.notify()).detach();
        let sessions = host.model::<SessionList>(cx);
        if let Some(sessions) = &sessions {
            cx.observe(sessions, |_, _, cx| cx.notify()).detach();
        }
        let calendar = Calendar::new();
        calendar.reveal(now_fraction());
        let activation = cx.observe_window_activation(window, |page, window, cx| {
            page.clock(window.is_window_active(), cx)
        });
        ScheduledPage {
            host,
            state: Scheduled::default(),
            fields,
            sessions,
            shown: false,
            tick: None,
            _activation: activation,
            focus: cx.focus_handle(),
            me: cx.weak_entity(),
            look: Look::Week,
            first: this_week().first,
            kinds: Kind::ALL.to_vec(),
            chosen: None,
            calendar,
            head_fold: Default::default(),
            moves_asked: 0,
            editor: None,
            held: None,
            inspector: None,
            timers: BTreeMap::new(),
            timers_reread: BTreeMap::new(),
            ops: Rc::default(),
        }
    }

    /// The days shown, in this computer's zone.
    pub(crate) fn days(&self) -> Days {
        Days::new(self.first, 7, local())
    }

    /// Gathers every operation and its occurrences in the week shown, as
    /// last read, for the views to draw: after a reading lands or is
    /// forgotten, the week moves, or now does.
    fn gather(&mut self) {
        let days = self.days();
        let mut read = Read::default();
        for (node, n) in &self.state.nodes {
            for p in n.list.iter().flatten() {
                read.prompts.push((node.as_str(), p));
            }
        }
        for (node, r) in &self.timers {
            for t in r.value.iter().flatten() {
                read.timers.push((node.as_str(), t));
            }
        }
        let ops = Ops::gather(&read, crate::ops::Window::new(days, Timestamp::now()));
        self.ops = Rc::new(ops);
    }

    /// Back to this week, now in view.
    pub(crate) fn today(&mut self, cx: &mut Context<Self>) {
        self.first = this_week().first;
        self.calendar.reveal(now_fraction());
        self.gather();
        self.read_all(cx);
    }

    pub(crate) fn step_week(&mut self, by: i64, cx: &mut Context<Self>) {
        self.first = self.days().shifted(by).first;
        self.gather();
        self.read_all(cx);
    }

    /// Forgets what a node out of reach gave the page.
    fn forget(&mut self, node: &str, cx: &mut Context<Self>) {
        if let Some(n) = self.state.nodes.get_mut(node) {
            n.forget();
        }
        if let Some(r) = self.timers.get_mut(node) {
            r.forget();
        }
        self.timers_reread.remove(node);
        self.gather();
        cx.notify();
    }

    pub(crate) fn flip_look(&mut self, cx: &mut Context<Self>) {
        self.look = match self.look {
            Look::Week => Look::Agenda,
            Look::Agenda => Look::Week,
        };
        cx.notify();
    }

    pub(crate) fn flip_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        match self.kinds.iter().position(|k| *k == kind) {
            Some(i) => {
                self.kinds.remove(i);
            }
            None => self.kinds.push(kind),
        }
        cx.notify();
    }

    /// Shows an operation in the inspector, in the panel.
    pub(crate) fn choose(&mut self, key: OperationKey, cx: &mut Context<Self>) {
        if key.kind == Kind::Prompt {
            self.state.selected = Some((key.node.clone(), key.id.clone()));
        }
        if self.chosen.as_ref() != Some(&key) {
            self.state.notice = None;
            self.state.error = None;
        }
        self.chosen = Some(key);
        let page = cx.entity();
        let inspector = self
            .inspector
            .get_or_insert_with(|| cx.new(|cx| Inspector::new(&page, cx)))
            .clone();
        self.host.show_panel(
            ahjo_app_kit::panel::Panel::new(crate::inspector::PANEL, inspector).on_its_page(),
            cx,
        );
        cx.notify();
    }

    /// The inspector was put away.
    pub(crate) fn unchoose(&mut self, cx: &mut Context<Self>) {
        self.chosen = None;
        cx.notify();
    }

    /// A node's device and environment, for words.
    pub(crate) fn node_name(&self, node: &str, cx: &gpui::App) -> String {
        self.host
            .nodes(cx)
            .into_iter()
            .find(|n| n.id.as_str() == node)
            .map(|n| format!("{} ({})", n.device, n.environment))
            .unwrap_or_else(|| node.to_string())
    }

    /// Runs `C` on `node` and hands its answer, or the words of why it
    /// failed, to `done`.
    fn call<C: TypedCommand>(
        &mut self,
        node: &str,
        input: C,
        done: impl FnOnce(&mut Self, Result<C::Output, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let asked = self.host.call(NodeId(node.to_string()), input, cx);
        cx.spawn(async move |this, cx| {
            let answer = asked.await.map_err(|e| e.message);
            let _ = this.update(cx, |page, cx| done(page, answer, cx));
        })
        .detach();
    }

    /// Runs `C` on `node` for a source the page shows beside the prompts:
    /// a node that does not serve it (its area is off or absent) has none
    /// of it, which is no error to show.
    fn read_source<C: TypedCommand>(
        &mut self,
        node: &str,
        input: C,
        done: impl FnOnce(&mut Self, Result<Option<C::Output>, String>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let asked = self.host.call(NodeId(node.to_string()), input, cx);
        cx.spawn(async move |this, cx| {
            let answer = match asked.await {
                Ok(out) => Ok(Some(out)),
                Err(e) if e.code == "unknown_command" => Ok(None),
                Err(e) => Err(e.message),
            };
            let _ = this.update(cx, |page, cx| done(page, answer, cx));
        })
        .detach();
    }

    /// Reads every live node's prompts and timers (the page opened,
    /// the week moved, Refresh).
    pub(crate) fn read_all(&mut self, cx: &mut Context<Self>) {
        for node in self.host.nodes(cx) {
            self.read(node.id.as_str(), cx);
            self.read_others(node.id.as_str(), cx);
        }
        cx.notify();
    }

    /// Reads a node's timers in the week shown, by the calendar's days:
    /// the node is told the calendar's zone. They do not tell the page
    /// when they change: they are read as the page opens, as the week moves,
    /// on Refresh, and once after a start they listed as coming has passed
    /// ([`Self::reread_passed`]).
    pub(crate) fn read_others(&mut self, node: &str, cx: &mut Context<Self>) {
        let days = self.days();
        let (from, until) = days.span();
        let ms = |t: Timestamp| t.as_millisecond().max(0) as u64;
        let window = (ms(from), ms(until));
        let stamp = self.timers.entry(node.to_string()).or_default().ask();
        let at = node.to_string();
        self.read_source(
            node,
            TimerList {
                from: Some(window.0),
                until: Some(window.1),
                // A zone without a name (none in practice: the calendar's
                // is looked up by its name) leaves the node's own.
                zone: days.zone.iana_name().map(str::to_string),
            },
            move |page, answer, cx| {
                ANSWERS.with(|a| a.set(a.get() + 1));
                // Only the last read's answer is taken: one for a week no
                // longer shown, or overtaken by a newer read, is dropped.
                // So is one asked before the node went out of reach.
                let Some(r) = page.timers.get_mut(&at).filter(|r| r.latest(stamp)) else {
                    return;
                };
                match answer {
                    Ok(Some(listed)) => {
                        r.notes = listed.errors;
                        r.done(Ok(listed.timers));
                    }
                    Ok(None) => r.done(Ok(vec![])),
                    Err(e) => r.done(Err(e)),
                }
                page.gather();
                cx.notify();
            },
            cx,
        );
    }

    /// The sessions on `node` a prompt may send to, by name.
    pub(crate) fn sessions_on(&self, node: &str, cx: &App) -> Vec<Session> {
        let Some(list) = &self.sessions else {
            return vec![];
        };
        let mut sessions: Vec<Session> = list
            .read(cx)
            .sessions
            .iter()
            .filter(|s| s.node == node)
            .map(|s| Session {
                id: s.id.clone(),
                name: s.name.clone(),
                user: s.user.clone(),
            })
            .collect();
        sessions.sort_by(|a, b| a.name.cmp(&b.name));
        sessions
    }

    /// Reads one node's prompts, once.
    pub(crate) fn read(&mut self, node: &str, cx: &mut Context<Self>) {
        let n = self.state.nodes.entry(node.to_string()).or_default();
        if n.reading {
            n.reread = true;
            return;
        }
        let stamp = n.ask();
        let at = node.to_string();
        self.call(
            node,
            ScheduledList { full: Some(true) },
            move |page, answer, cx| {
                ANSWERS.with(|a| a.set(a.get() + 1));
                // One asked before the node went out of reach is dropped.
                let Some(n) = page.state.nodes.get_mut(&at).filter(|n| n.latest(stamp)) else {
                    return;
                };
                if std::mem::take(&mut n.reread) {
                    n.reading = false;
                    page.read(&at, cx);
                    return;
                }
                let before = page
                    .state
                    .selected_prompt()
                    .map(|(n, t)| (n.to_string(), t.clone()));
                let answer = answer.and_then(|listed| {
                    listed
                        .scheduled_prompts
                        .into_iter()
                        .map(|listed| match listed {
                            ListedPrompt::Full(prompt) => Ok(*prompt),
                            ListedPrompt::Summary(_) => {
                                Err("The node listed its prompts without their text.".to_string())
                            }
                        })
                        .collect()
                });
                let ok = answer.is_ok();
                page.state.nodes.entry(at).or_default().listed(answer);
                page.gather();
                let after = page
                    .state
                    .selected_prompt()
                    .map(|(n, t)| (n.to_string(), t.clone()));
                if before != after && ok {
                    page.state.notice = None;
                }
                cx.notify();
            },
            cx,
        );
    }

    /// Now moves every [`TICK`] while the page is shown in the active
    /// window, and nothing runs otherwise. Coming forward moves it at once.
    fn clock(&mut self, active: bool, cx: &mut Context<Self>) {
        if !(self.shown && active) {
            self.tick = None;
            return;
        }
        if self.tick.is_some() {
            return;
        }
        self.now_moved(cx);
        self.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |page, cx| page.now_moved(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// Now has moved: the operations are gathered again, and a node whose
    /// timer has started since it was read is read again.
    fn now_moved(&mut self, cx: &mut Context<Self>) {
        self.gather();
        self.reread_passed(cx);
        cx.notify();
    }

    /// While the week shown holds now, reads a node's timers again, once,
    /// when a start they listed as coming has passed by [`GRACE`]: the start
    /// is then in the journal and the next one is systemd's to say. A start
    /// still listed as passed after that read is not read for again.
    fn reread_passed(&mut self, cx: &mut Context<Self>) {
        let now = Timestamp::now();
        let (from, until) = self.days().span();
        if now < from || now >= until {
            return;
        }
        let due = now.as_millisecond().max(0) as u64;
        let grace = GRACE.as_millis() as u64;
        let passed: Vec<(String, u64)> = self
            .timers
            .iter()
            .filter(|(_, r)| !r.reading)
            .filter_map(|(node, r)| {
                let latest = r
                    .value
                    .iter()
                    .flatten()
                    .filter_map(|t| t.next)
                    .filter(|next| next + grace <= due)
                    .max()?;
                let read_for = self.timers_reread.get(node).copied().unwrap_or(0);
                (latest > read_for).then(|| (node.clone(), latest))
            })
            .collect();
        for (node, latest) in passed {
            self.timers_reread.insert(node.clone(), latest);
            self.read_others(&node, cx);
        }
    }

    /// Fills the fields from the form just opened.
    fn fill(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.state.form else {
            return;
        };
        let fields = &self.fields;
        let pairs = [
            (fields.prompt.clone(), f.prompt.clone()),
            (fields.every.clone(), f.schedule.every_value.clone()),
            (fields.time.clone(), f.schedule.time.clone()),
            (fields.date.clone(), f.schedule.date.clone()),
            (fields.day.clone(), f.schedule.day_of_month.to_string()),
            (fields.cron.clone(), f.schedule.cron.clone()),
        ];
        for (field, text) in pairs {
            field.update(cx, |f, cx| f.set(&text, false, cx));
        }
    }

    /// Opens the editor on `form` beside `spot`, with the keyboard in its
    /// prompt; `held` is the slot it was opened from, drawn held on the
    /// week while it is open. One editor at a time: an open one with
    /// changes asks first.
    pub(crate) fn open(
        &mut self,
        form: PromptForm,
        spot: Spot,
        held: Option<Zoned>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.state.may_leave(now_ms()) {
            cx.notify();
            return;
        }
        if let Some(old) = self.editor.take() {
            // Its dismiss lets its form go.
            self.host.close_popup(old, cx);
        }
        self.state.open(form, now_ms());
        self.fill(cx);
        self.held = held;
        let view = popup::drawn(
            &cx.entity(),
            |p: &mut Self, w, cx| Some(p.editor(w, cx)),
            cx,
        );
        let (asked, closed) = (cx.entity().downgrade(), cx.entity().downgrade());
        self.editor = self.host.popup(
            Popup::beside(spot, view)
                .focus(self.fields.prompt.focus_handle(cx))
                .outside(Outside::Keep)
                .may_close(move |_, cx| {
                    asked
                        .update(cx, |p, cx| {
                            let may = !p.state.busy && p.state.may_leave(now_ms());
                            cx.notify();
                            may
                        })
                        .unwrap_or(true)
                })
                .on_dismiss(move |window, cx| {
                    let _ = closed.update(cx, |p, cx| p.editor_closed(window, cx));
                }),
            cx,
        );
        field::focus(&self.fields.prompt, window, cx);
        cx.notify();
    }

    /// The editor is gone (saved, Cancel, Escape): its form with it.
    fn editor_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.held = None;
        self.state.form = None;
        self.state.dirty = false;
        self.state.discard_armed = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A press on an empty slot of the week: a new prompt there, sent once
    /// at that time unless another preset is chosen.
    pub(crate) fn new_at(
        &mut self,
        slot: Zoned,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut form = PromptForm::new(&self.new_node(cx), vec![]);
        form.schedule = ScheduleForm::at_slot(&slot);
        self.open(form, spot, Some(slot), window, cx);
    }

    /// Tab goes on to the form's next field: the prompt, the schedule's
    /// one field, the name, and round again.
    fn next_field(&mut self, from: Field, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.state.form else {
            return;
        };
        let fields = &self.fields;
        let measure = match form.schedule.mode {
            Mode::Every => &fields.every,
            Mode::Once => &fields.date,
            Mode::Daily | Mode::Weekdays | Mode::Weekly | Mode::Monthly => &fields.time,
            Mode::Cron => &fields.cron,
        };
        let to = match from {
            Field::Prompt => measure,
            Field::Date => &fields.time,
            Field::Time if form.schedule.mode == Mode::Monthly => &fields.day,
            Field::Every | Field::Time | Field::Day | Field::Cron => &fields.prompt,
        };
        if matches!(from, Field::Prompt) {
            ahjo_app_kit::widgets::finder::focus(&fields.send_to, window, cx);
            return;
        }
        field::focus(to, window, cx);
        // What is there is selected, so typing replaces it.
        to.update(cx, |f, cx| {
            let text = f.text.clone();
            f.set(&text, true, cx);
        });
    }

    /// The form's fields are gone from the page but one still holds the
    /// keyboard (the form was saved or left): the list takes it back.
    pub(crate) fn keys_to_list(&self, window: &mut Window, cx: &mut Context<Self>) {
        let f = &self.fields;
        let held = [
            &f.prompt,
            &f.every,
            &f.time,
            &f.date,
            &f.day,
            &f.cron,
            &f.send_to.read(cx).query,
        ]
        .iter()
        .any(|field| field.read(cx).is_focused(window));
        if self.state.form.is_none() && held {
            window.focus(&self.focus, cx);
        }
    }

    /// The page's keys: N a new prompt, T this week, the arrows the
    /// weeks before and after, A the week or the agenda.
    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Typed into the search, a letter or an arrow is the search's.
        if event.keystroke.modifiers.modified()
            || self.state.form.is_some()
            || self.fields.search.read(cx).is_focused(window)
        {
            return;
        }
        match event.keystroke.key.as_str() {
            "n" => self.new_prompt(window, cx),
            "t" => self.today(cx),
            "left" => self.step_week(-1, cx),
            "right" => self.step_week(1, cx),
            "a" => self.flip_look(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The node a new prompt goes on: the chosen prompt's, else the first
    /// live node (the serving node's).
    fn new_node(&self, cx: &App) -> String {
        self.state
            .selected
            .as_ref()
            .map(|(n, _)| n.clone())
            .or_else(|| {
                self.host
                    .nodes(cx)
                    .first()
                    .map(|n| n.id.as_str().to_string())
            })
            .unwrap_or_default()
    }

    /// New prompt from the head's New or N: beside where the pointer is,
    /// sent once tomorrow at nine unless another preset is chosen.
    pub(crate) fn new_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_prompt_at(Spot::here(window, cx), window, cx);
    }

    /// New prompt beside `spot` (the New pressed).
    pub(crate) fn new_prompt_at(
        &mut self,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let node = self.new_node(cx);
        let mut form = PromptForm::new(&node, vec![]);
        // Once, at the next whole hour here: the nearest time that is not
        // already gone.
        let next = Zoned::now().with_time_zone(local()).round(
            jiff::ZonedRound::new()
                .smallest(jiff::Unit::Hour)
                .mode(jiff::RoundMode::Ceil),
        );
        if let Ok(next) = next {
            form.schedule = ScheduleForm::at_slot(&next);
        } else {
            form.schedule.mode = Mode::Once;
        }
        self.open(form, spot, None, window, cx);
    }

    /// The editor on a prompt, beside `spot`.
    pub(crate) fn edit(
        &mut self,
        node: &str,
        id: &str,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(prompt) = self.state.prompt(node, id).cloned() {
            self.open(PromptForm::edit(node, &prompt), spot, None, window, cx);
        }
    }

    /// What the user did in the sessions' finder: a session taken or
    /// marked is added, or let go when it was chosen; done there, the
    /// keyboard goes on to the time.
    fn sent_to(
        &mut self,
        finder: &Entity<Finder>,
        ev: &FinderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids: Vec<gpui::SharedString> = match ev {
            FinderEvent::Take(id) | FinderEvent::Mark(id) => vec![id.clone()],
            FinderEvent::MarkAll(ids) => ids.clone(),
            FinderEvent::Leave => {
                field::focus(&self.fields.time, window, cx);
                return;
            }
        };
        for id in ids {
            if let Some((node, target)) = crate::editor::target_of(&id) {
                self.pick(&node, &target, cx);
            }
        }
        if matches!(ev, FinderEvent::Take(_)) {
            finder.update(cx, |f, cx| f.clear(cx));
        }
    }

    /// Adds or removes a session as a target. A session of another node
    /// moves a new prompt there, with its sessions; an edited prompt stays on
    /// its node.
    pub(crate) fn pick(&mut self, node: &str, target: &Target, cx: &mut Context<Self>) {
        let target = target.clone();
        let Some(form) = &self.state.form else {
            return;
        };
        if form.node != node {
            if form.id.is_some() {
                let named = self.node_name(&form.node.clone(), cx);
                self.state.notice = Some(format!(
                    "This prompt is kept on {named}; its sessions are there."
                ));
                cx.notify();
                return;
            }
            let moved = !form.targets.is_empty();
            self.state.change(|f| {
                f.node = node.to_string();
                f.targets = vec![target];
            });
            if moved {
                let named = self.node_name(node, cx);
                self.state.notice = Some(format!(
                    "A prompt sends into one node's sessions: now {named}."
                ));
            }
            cx.notify();
            return;
        }
        self.state.change(|f| f.toggle(target));
        cx.notify();
    }

    /// Whether a prompt's send at `start` moves by dragging: it is coming,
    /// will go out (on, not paused, not held), and its schedule is a preset
    /// that has a time (not Every or Cron).
    pub(crate) fn moves(&self, key: &OperationKey, start: Timestamp) -> bool {
        key.kind == Kind::Prompt
            && start > Timestamp::now()
            && self.state.prompt(&key.node, &key.id).is_some_and(|p| {
                // Only a send that will go out moves: a save clears a hold,
                // so dragging a held send would release it.
                p.live()
                    && p.held.is_empty()
                    && ScheduleForm::of(&p.schedule).moved(start, start).is_some()
            })
    }

    /// A prompt's send at `from` dropped at `to`: its schedule moves as its
    /// preset reads ([`ScheduleForm::moved`]) through the node's edit, and
    /// the prompt is shown. It is drawn where the node puts it; a refused
    /// move stays put and its inspector says why.
    pub(crate) fn move_send(
        &mut self,
        key: OperationKey,
        from: Timestamp,
        to: Zoned,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.state.prompt(&key.node, &key.id) else {
            return;
        };
        let mut form = PromptForm::edit(&key.node, prompt);
        // The moved prompt is the one shown, so its inspector says how the
        // move went.
        self.choose(key.clone(), cx);
        let Some(moved) = form.schedule.moved(from, to.timestamp()) else {
            return;
        };
        if moved == form.schedule {
            return;
        }
        form.schedule = moved;
        if let Some(why) = form.error() {
            self.state.error = Some(why.into());
            cx.notify();
            return;
        }
        let Save::Edit(edit) = form.save() else {
            return;
        };
        let when = describe(&form.schedule.schedule());
        let node = key.node.clone();
        self.moves_asked += 1;
        let asked = self.moves_asked;
        self.call(
            &node,
            edit,
            move |page: &mut Self, answer: Result<ScheduledPromptResult, String>, cx| {
                // A move dropped again before this answer came is the one
                // to show; the node's list says where the prompt now is.
                if asked != page.moves_asked {
                    page.read(&key.node, cx);
                    return;
                }
                match answer {
                    Ok(saved) => {
                        let at = key.node.clone();
                        page.state
                            .nodes
                            .entry(at.clone())
                            .or_default()
                            .put(saved.scheduled_prompt);
                        page.state.error = None;
                        page.state.notice = Some(format!("Moved: {when}."));
                        page.gather();
                        page.read(&at, cx);
                    }
                    Err(e) => page.state.error = Some(format!("Not moved: {e}")),
                }
                cx.notify();
            },
            cx,
        );
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.state.form.clone() else {
            return;
        };
        if let Some(why) = form.error() {
            self.state.error = Some(why.into());
            cx.notify();
            return;
        }
        self.state.busy = true;
        self.state.error = None;
        let (node, save) = (form.node.clone(), form.save());
        let notice = if form.id.is_some() {
            "Prompt updated."
        } else if form.copy_of.is_some() {
            "Prompt duplicated, paused."
        } else {
            "Prompt scheduled."
        };
        let at = node.clone();
        let done = move |page: &mut Self,
                         answer: Result<ScheduledPromptResult, String>,
                         cx: &mut Context<Self>| {
            let sc = &mut page.state;
            sc.busy = false;
            match answer {
                Ok(saved) => {
                    sc.selected = Some((at.clone(), saved.scheduled_prompt.id.clone()));
                    sc.dirty = false;
                    let chosen = OperationKey {
                        node: at.clone(),
                        kind: Kind::Prompt,
                        id: saved.scheduled_prompt.id.clone(),
                    };
                    sc.nodes
                        .entry(at.clone())
                        .or_default()
                        .put(saved.scheduled_prompt);
                    match page.editor.take() {
                        Some(id) => page.host.close_popup(id, cx),
                        None => page.state.form = None,
                    }
                    page.gather();
                    page.read(&at, cx);
                    page.choose(chosen, cx);
                    page.state.notice = Some(notice.into());
                }
                Err(e) => sc.error = Some(e),
            }
            cx.notify();
        };
        match save {
            Save::Create(create) => self.call(&node, create, done, cx),
            Save::Edit(edit) => self.call(&node, edit, done, cx),
            Save::Copy(copy, mut edit) => {
                let at = node.clone();
                self.call(
                    &node,
                    copy,
                    move |page, copied, cx| match copied {
                        Ok(copied) => {
                            // The copy exists now: the form edits it from
                            // here on, so a retry after a refused edit does
                            // not make another, and the list shows it.
                            let (id, name) =
                                (copied.scheduled_prompt.id, copied.scheduled_prompt.name);
                            if let Some(form) = page.state.form.as_mut() {
                                form.id = Some(id.clone());
                                form.copy_of = None;
                            }
                            page.read(&at, cx);
                            edit.id = id;
                            page.call(
                                &at,
                                edit,
                                move |page, edited, cx| {
                                    done(
                                        page,
                                        edited.map_err(|e| {
                                            format!(
                                                "{name} is saved, paused, without your changes: {e}"
                                            )
                                        }),
                                        cx,
                                    )
                                },
                                cx,
                            );
                        }
                        Err(e) => done(page, Err(e), cx),
                    },
                    cx,
                )
            }
        }
        cx.notify();
    }

    /// Pause, resume or send now.
    pub(crate) fn act(
        &mut self,
        node: &str,
        prompt: &ScheduledPrompt,
        act: Act,
        cx: &mut Context<Self>,
    ) {
        self.state.busy = true;
        self.state.error = None;
        let (at, targets) = (node.to_string(), prompt.targets.len());
        let done = move |page: &mut Self,
                         answer: Result<(ScheduledPrompt, Option<SendEntry>), String>,
                         cx: &mut Context<Self>| {
            let sc = &mut page.state;
            sc.busy = false;
            match answer {
                Ok((prompt, send)) => {
                    sc.notice = Some(match (act, &send) {
                        (Act::Send, Some(send)) => Scheduled::sent_words(send, targets),
                        (Act::Pause, _) => "Prompt paused.".into(),
                        _ => "Prompt resumed.".into(),
                    });
                    sc.nodes.entry(at.clone()).or_default().put(prompt);
                    page.gather();
                    page.read(&at, cx);
                }
                // Why it is held is said beside the prompt (the hold is
                // announced, so it reads again): not twice.
                Err(e) if e.starts_with(ahjo_scheduled_contract::HELD) => {
                    sc.error = Some("Nothing was sent: the prompt is held.".into());
                }
                Err(e) => sc.error = Some(e),
            }
            cx.notify();
        };
        let (id, by) = (prompt.id.clone(), Some(USER.to_string()));
        let prompt_only = |answer: Result<ScheduledPromptResult, String>| {
            answer.map(|done| (done.scheduled_prompt, None))
        };
        match act {
            Act::Send => self.call(
                node,
                ScheduledSend { id, by },
                move |page, answer, cx| {
                    done(
                        page,
                        answer.map(|sent| (sent.scheduled_prompt, Some(sent.send))),
                        cx,
                    )
                },
                cx,
            ),
            Act::Pause => self.call(
                node,
                ScheduledPause { id, by },
                move |page, answer, cx| done(page, prompt_only(answer), cx),
                cx,
            ),
            Act::Resume => self.call(
                node,
                ScheduledResume { id, by },
                move |page, answer, cx| done(page, prompt_only(answer), cx),
                cx,
            ),
        }
        cx.notify();
    }

    /// Opens a form for a copy of the prompt, to change what should
    /// differ; the copy is saved, paused, only when the form is.
    pub(crate) fn duplicate(
        &mut self,
        node: &str,
        id: &str,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.state.prompt(node, id).cloned() else {
            return;
        };
        self.open(PromptForm::duplicate(node, &prompt), spot, None, window, cx);
    }

    /// Deletes the prompt; the menu that offers it has asked twice.
    pub(crate) fn delete(&mut self, node: &str, id: &str, cx: &mut Context<Self>) {
        if self.state.busy {
            return;
        }
        self.state.busy = true;
        let (at, gone) = (node.to_string(), id.to_string());
        self.call(
            node,
            ScheduledDelete { id: id.to_string() },
            move |page, answer, cx| {
                let sc = &mut page.state;
                sc.busy = false;
                match answer {
                    Ok(_) => {
                        sc.notice = Some("Prompt deleted.".into());
                        if sc.form.as_ref().and_then(|f| f.id.as_deref()) == Some(gone.as_str()) {
                            sc.dirty = false;
                            match page.editor.take() {
                                Some(id) => page.host.close_popup(id, cx),
                                None => page.state.form = None,
                            }
                        }
                        if page.chosen.as_ref().is_some_and(|k| k.id == gone) {
                            page.chosen = None;
                            page.host.close_panel(crate::inspector::PANEL, cx);
                        }
                        let sc = &mut page.state;
                        if let Some(list) = sc.nodes.get_mut(&at).and_then(|n| n.list.as_mut()) {
                            list.retain(|t| t.id != gone);
                        }
                        page.gather();
                        page.read(&at, cx);
                    }
                    Err(e) => sc.error = Some(e),
                }
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }
}

/// What a prompt's head offers to do to it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Send,
    Pause,
    Resume,
}

/// This computer's zone, which the week is drawn in.
pub(crate) fn local() -> jiff::tz::TimeZone {
    ahjo_core::zone::named(&crate::form::local_zone()).unwrap_or_else(jiff::tz::TimeZone::system)
}

/// The week now is in.
pub(crate) fn this_week() -> Days {
    Days::week_of(Timestamp::now(), local())
}

/// How far through its day now is.
fn now_fraction() -> f32 {
    this_week().time_of_day(Timestamp::now())
}

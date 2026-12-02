//! The page: what it reads from each node, what the form changes, and the
//! requests that save, act and delete. Drawing is in [`crate::view`].

use std::time::Duration;

use ahjo_app_kit::hub::now_ms;
use ahjo_app_kit::link::client::LinkState;
use ahjo_app_kit::widgets::cursor;
use ahjo_app_kit::widgets::field::{self, FieldEvent, TextField};
use ahjo_app_kit::{Host, Page};
use ahjo_core::NodeId;
use ahjo_core::TypedCommand;
use ahjo_scheduled_contract::commands::{
    ListedPrompt, ScheduledDelete, ScheduledList, ScheduledPause, ScheduledPromptResult,
    ScheduledResume, ScheduledSend,
};
use ahjo_scheduled_contract::{CHANGED, ScheduledPrompt, SendEntry, Target, WATCH};
use ahjo_terminals_contract::SessionList;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, KeyDownEvent, ScrollHandle, Window,
};

use crate::form::{Mode, PromptForm, Save};
use crate::state::Scheduled;
use ahjo_scheduled_contract::USER;

/// How often the countdowns move: CHROTE's.
const TICK: Duration = Duration::from_secs(30);

/// The page's text fields.
pub(crate) struct Fields {
    pub prompt: Entity<TextField>,
    pub name: Entity<TextField>,
    pub every: Entity<TextField>,
    pub time: Entity<TextField>,
    pub cron: Entity<TextField>,
}

#[derive(Clone, Copy)]
enum Field {
    Prompt,
    Name,
    Every,
    Time,
    Cron,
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
    /// The countdown clock runs (only while the page is shown).
    ticking: bool,
    /// The keyboard's place while no form is open: the list's keys.
    pub(crate) focus: FocusHandle,
    /// The list's scroll, so the keys keep the chosen prompt in view.
    pub(crate) scroll: ScrollHandle,
    /// The chosen prompt moved by a key: the next draw scrolls to it.
    pub(crate) reveal: bool,
    /// The week as last worked out, and what it was worked out from.
    pub(crate) week: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::week::Week>)>>,
    /// The week's axis as last laid out, for where its words fit.
    pub(crate) axis: crate::week::Measured,
    /// Itself, for its keys as the keys panel runs them.
    me: gpui::WeakEntity<Self>,
}

impl Page for ScheduledPage {
    const ID: &'static str = crate::NAME;
    const TITLE: &'static str = "Scheduled";
    const KEY: Option<char> = Some('S');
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
    fn link(
        &mut self,
        node: &NodeId,
        state: Option<LinkState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown && state == Some(LinkState::Open) {
            self.read(node.as_str(), cx);
        }
    }

    fn shown(&mut self, shown: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = shown;
        if shown {
            self.read_all(cx);
        }
    }

    /// The keys the list takes, so the keys panel lists them.
    fn chords(&self, _: &App) -> Vec<ahjo_app_kit::chords::Chord> {
        let (new, edit) = (self.me.clone(), self.me.clone());
        vec![
            ahjo_app_kit::chords::Chord::on_page("N", "New scheduled prompt", move |window, cx| {
                let _ = new.update(cx, |page, cx| page.new_prompt(window, cx));
            }),
            ahjo_app_kit::chords::Chord::on_page("Enter", "Edit the prompt", move |window, cx| {
                let _ = edit.update(cx, |page, cx| page.edit_shown(window, cx));
            }),
        ]
    }
}

impl ScheduledPage {
    pub fn new(host: Host, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
                        Field::Name => form.name = text,
                        Field::Every => form.schedule.every_value = text,
                        Field::Time => form.schedule.time = text,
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
            prompt: make(Field::Prompt, "Continue if work is clear…", true),
            name: make(
                Field::Name,
                "Defaults to the first line of the prompt",
                false,
            ),
            every: make(Field::Every, "30", false),
            time: make(Field::Time, "HH:MM", false),
            cron: make(Field::Cron, "minute hour day month weekday", false),
        };
        let sessions = host.model::<SessionList>(cx);
        if let Some(sessions) = &sessions {
            cx.observe(sessions, |_, _, cx| cx.notify()).detach();
        }
        ScheduledPage {
            host,
            state: Scheduled::default(),
            fields,
            sessions,
            shown: false,
            ticking: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            reveal: false,
            week: Default::default(),
            axis: Default::default(),
            me: cx.weak_entity(),
        }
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

    /// Reads every live node's prompts (the page opened).
    pub(crate) fn read_all(&mut self, cx: &mut Context<Self>) {
        for node in self.host.nodes(cx) {
            self.read(node.id.as_str(), cx);
        }
        self.tick(cx);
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
        n.reading = true;
        let at = node.to_string();
        self.call(
            node,
            ScheduledList { full: Some(true) },
            move |page, answer, cx| {
                let n = page.state.nodes.entry(at.clone()).or_default();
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

    /// The countdowns move every 30 s while the page is shown.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let go_on = this
                    .update(cx, |page, cx| {
                        if !page.shown {
                            page.ticking = false;
                        }
                        cx.notify();
                        page.shown
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }

    /// Fills the fields from the form just opened.
    fn fill(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.state.form else {
            return;
        };
        let fields = &self.fields;
        let pairs = [
            (fields.prompt.clone(), f.prompt.clone()),
            (fields.name.clone(), f.name.clone()),
            (fields.every.clone(), f.schedule.every_value.clone()),
            (fields.time.clone(), f.schedule.time.clone()),
            (fields.cron.clone(), f.schedule.cron.clone()),
        ];
        for (field, text) in pairs {
            field.update(cx, |f, cx| f.set(&text, false, cx));
        }
    }

    /// Opens the form with the keyboard in its prompt.
    pub(crate) fn open(&mut self, form: PromptForm, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.open(form, now_ms()) {
            self.fill(cx);
            field::focus(&self.fields.prompt, window, cx);
        }
        cx.notify();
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
            Mode::Daily | Mode::Weekly => &fields.time,
            Mode::Cron => &fields.cron,
        };
        let to = match from {
            Field::Prompt => measure,
            Field::Every | Field::Time | Field::Cron => &fields.name,
            Field::Name => &fields.prompt,
        };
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
        let held = [&f.prompt, &f.name, &f.every, &f.time, &f.cron]
            .iter()
            .any(|field| field.read(cx).is_focused(window));
        if self.state.form.is_none() && held {
            window.focus(&self.focus, cx);
        }
    }

    /// The list's keys: the arrows, Home and End choose a prompt, Enter
    /// edits it, N starts a new one; Esc leaves the form.
    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.state.form.is_some() {
            if key != "escape" {
                return;
            }
            self.state.close(now_ms());
        } else {
            let order = self.order(cx);
            let at = self
                .shown_prompt()
                .and_then(|(n, t)| order.iter().find(|(on, id)| on == n && *id == t.id))
                .cloned();
            let step = match key {
                "enter" => {
                    if self.edit_shown(window, cx) {
                        cx.stop_propagation();
                    }
                    return;
                }
                "n" => {
                    self.new_prompt(window, cx);
                    cx.stop_propagation();
                    return;
                }
                key => match cursor::Step::of_key(
                    key,
                    cursor::page_rows(self.scroll.bounds().size.height),
                ) {
                    Some(step) => step,
                    None => return,
                },
            };
            let Some(to) = cursor::step(&order, at.as_ref(), step) else {
                return;
            };
            let to = &to;
            if self.state.selected.as_ref() != Some(to) {
                self.state.notice = None;
                self.state.error = None;
            }
            self.state.selected = Some(to.clone());
            self.reveal = true;
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Edit opens on the prompt on show; whether there was one.
    pub(crate) fn edit_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((node, prompt)) = self.shown_prompt() else {
            return false;
        };
        let form = PromptForm::edit(node, prompt);
        self.open(form, window, cx);
        true
    }

    /// New prompt: on the node of the selected prompt, or the first live node
    /// (the serving node's).
    pub(crate) fn new_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let node = self
            .state
            .selected
            .as_ref()
            .map(|(n, _)| n.clone())
            .or_else(|| {
                self.host
                    .nodes(cx)
                    .first()
                    .map(|n| n.id.as_str().to_string())
            })
            .unwrap_or_default();
        self.open(PromptForm::new(&node, vec![]), window, cx);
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
                    sc.notice = Some(notice.into());
                    sc.selected = Some((at.clone(), saved.scheduled_prompt.id.clone()));
                    sc.nodes
                        .entry(at.clone())
                        .or_default()
                        .put(saved.scheduled_prompt);
                    sc.form = None;
                    sc.dirty = false;
                    page.read(&at, cx);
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
    pub(crate) fn duplicate(&mut self, node: &str, id: &str, cx: &mut Context<Self>) {
        let Some(prompt) = self.state.prompt(node, id).cloned() else {
            return;
        };
        if self
            .state
            .open(PromptForm::duplicate(node, &prompt), now_ms())
        {
            self.fill(cx);
        }
        cx.notify();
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
                            sc.form = None;
                            sc.dirty = false;
                        }
                        if let Some(list) = sc.nodes.get_mut(&at).and_then(|n| n.list.as_mut()) {
                            list.retain(|t| t.id != gone);
                        }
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

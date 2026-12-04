//! What a seat's agent did, in the step's panel once its session has
//! closed: read from its harness's own conversation on the node, its words
//! in order with the actions it took folded under each, for the attempt
//! the panel shows. A file it read or changed opens beside, a change opens
//! in place, and the raw conversation is a click away in Files.
//!
//! A closed seat's conversation no longer changes, so it is read once per
//! attempt. A read that failed is asked again when the run moves on, or
//! when the user asks.
use super::*;
use crate::store::conversation::{self as told, Change};
use crate::store::seats::{self, State};
use ahjo_app_kit::theme::{FAMILY, Theme};
use ahjo_relays_contract::{
    Action, Said, SeatConversation, Speaker,
    run_commands::{RunRead, RunReadShown},
};
use gpui::{AnyElement, SharedString};
use std::collections::{BTreeMap, BTreeSet};

/// The clock's column beside each thing said.
const TIME_W: f32 = 40.;

/// A seat of a step: `(step, seat)`.
type SeatOf = (String, String);
/// A seat's attempt.
type Told = (SeatOf, i64);

/// One seat's conversation in one attempt, as last read.
enum Read {
    Asking,
    Told(Box<SeatConversation>),
    /// Why it did not read, and the run's event count then.
    Failed(String, usize),
}

/// The open step's closed seats: what each did in an attempt, and what is
/// unfolded in it.
#[derive(Default)]
pub(super) struct Conversations {
    read: BTreeMap<Told, Read>,
    /// Things said whose actions show, by their place.
    unfolded: BTreeSet<(Told, usize)>,
    /// Runs of one tool shown action by action: the thing said and the
    /// run's first action.
    runs: BTreeSet<(Told, usize, usize)>,
    /// Changes shown in place: the thing said and the action.
    changes: BTreeSet<(Told, usize, usize)>,
    /// Seats whose every action shows.
    all: BTreeSet<Told>,
}

impl RelaysPage {
    /// The attempt step `step`'s panel shows, once its attempts are read.
    fn panel_attempt(&self, step: &str) -> Option<i64> {
        let attempts = self.run.attempts.as_ref()?;
        let step_attempts = attempts.steps.iter().find(|s| s.step_id == step)?;
        self.shown_attempt(step, step_attempts).map(|a| a.attempt)
    }

    /// The seats of step `step` whose session has closed and that sat in
    /// the attempt its panel shows.
    pub(super) fn told_seats(&self, step: &str) -> Vec<String> {
        let (Some(run), Some(all)) = (self.selected_run(), self.run.attempts.as_ref()) else {
            return vec![];
        };
        let Some(shown) = all
            .steps
            .iter()
            .find(|s| s.step_id == step)
            .and_then(|at| self.shown_attempt(step, at))
        else {
            return vec![];
        };
        let mut closed: Vec<String> = vec![];
        let mut seen: Vec<String> = vec![];
        for sat in seats::seats(run).into_iter().rev() {
            if sat.step != step || seen.contains(&sat.seat) {
                continue;
            }
            seen.push(sat.seat.clone());
            let sat_in_shown = shown.seats.iter().any(|s| s.seat_id == sat.seat);
            if sat.state != State::Live && sat_in_shown {
                closed.push(sat.seat);
            }
        }
        closed.reverse();
        closed
    }

    /// Reads what the open step's closed seats did in the attempt its
    /// panel shows: once, or again after a failure once the run moved on.
    pub(super) fn read_conversations(&mut self, cx: &mut Context<Self>) {
        let (Some(step), Some(run)) = (self.run.inspect.clone(), self.selected_run()) else {
            return;
        };
        let (run_id, count) = (run.run_id.clone(), run.event_count);
        let Some(attempt) = self.panel_attempt(&step) else {
            return;
        };
        for seat in self.told_seats(&step) {
            let key = ((step.clone(), seat), attempt);
            let ask = match self.run.conversations.read.get(&key) {
                None => true,
                Some(Read::Failed(_, at)) => *at < count,
                Some(Read::Asking | Read::Told(_)) => false,
            };
            if ask {
                self.read_conversation(&run_id, key, count, cx);
            }
        }
    }

    fn read_conversation(&mut self, run: &str, key: Told, count: usize, cx: &mut Context<Self>) {
        let Some((node, _)) = self.state.selected.clone() else {
            return;
        };
        let ((step, seat), attempt) = key.clone();
        self.run
            .conversations
            .read
            .insert(key.clone(), Read::Asking);
        let asked = self.host.call(
            NodeId(node),
            RunRead {
                run: run.to_owned(),
                step,
                seat: Some(seat),
                attempt: Some(attempt),
            },
            cx,
        );
        let run = run.to_owned();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            let _ = this.update(cx, |page, cx| {
                // A read for a run no longer shown is let go.
                if page.run.selected.as_deref() != Some(&run) {
                    return;
                }
                let read = match result {
                    Ok(RunReadShown { conversation, .. }) => Read::Told(Box::new(conversation)),
                    Err(error) => Read::Failed(error.message, count),
                };
                page.run.conversations.read.insert(key, read);
                cx.notify();
            });
        })
        .detach();
    }

    /// What a closed seat's agent did in the attempt the panel shows: the
    /// head with the raw conversation, then its words.
    pub(super) fn seat_conversation(
        &self,
        t: &Theme,
        step: &str,
        seat: &str,
        who: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let of: SeatOf = (step.to_owned(), seat.to_owned());
        let id = format!("{step}-{seat}");
        let mut part = div()
            .debug_selector({
                let id = id.clone();
                move || format!("run-conversation-{id}")
            })
            .flex()
            .flex_col()
            .gap(px(TAB_GAP))
            .pt(px(TAB_GAP))
            .border_t_1()
            .border_color(t.divider);
        let Some(attempt) = self.panel_attempt(step) else {
            return part;
        };
        let key: Told = (of, attempt);
        let read = self.run.conversations.read.get(&key);
        let told = match read {
            Some(Read::Told(told)) => Some(told.as_ref()),
            _ => None,
        };
        part = part.child(self.conversation_head(t, &key, who, told, cx));
        let note = |words: String, colour| {
            div()
                .text_size(px(size::SMALL))
                .text_color(colour)
                .child(words)
        };
        let Some(told) = told else {
            return match read {
                Some(Read::Failed(error, _)) => {
                    let again = key.clone();
                    part.child(note(
                        format!("Its conversation did not read: {error}"),
                        t.error,
                    ))
                    .child(
                        pane::act(
                            t,
                            SharedString::from(format!("run-conversation-again-{id}")),
                            "Read again",
                        )
                        .debug_selector({
                            let id = id.clone();
                            move || format!("run-conversation-again-{id}")
                        })
                        .px_0()
                        .tooltip(kit::tip("Ask the node for it again"))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.run.conversations.read.remove(&again);
                            page.read_conversations(cx);
                            cx.notify();
                        })),
                    )
                }
                _ => part.child(note("Reading its conversation…".into(), t.dim)),
            };
        };
        if !told.missing.is_empty() {
            part = part.child(note(told.missing.clone(), t.dim));
        } else if told.said.is_empty() {
            part = part.child(note("Nothing was said in this attempt.".into(), t.dim));
        }
        if told.skipped > 0 {
            let lines = if told.skipped == 1 { "line" } else { "lines" };
            part = part.child(note(
                format!(
                    "{} {lines} of its conversation did not read and are left out; open the conversation for them.",
                    told.skipped
                ),
                t.needs,
            ));
        }
        for (index, said) in told.said.iter().enumerate() {
            part = part.child(self.said_view(t, &key, told, index, said, cx));
        }
        if told.truncated {
            part = part.child(note(
                "The rest is too long to tell here; open the conversation.".into(),
                t.dim,
            ));
        }
        part
    }

    /// The node a conversation's files are on: the seat's, else the one
    /// the page reads.
    fn files_node(&self, told: &SeatConversation) -> Option<String> {
        if told.node.is_empty() {
            self.state.selected.as_ref().map(|(node, _)| node.clone())
        } else {
            Some(told.node.clone())
        }
    }

    /// "What it did", Unfold all, and the conversation itself in Files.
    fn conversation_head(
        &self,
        t: &Theme,
        key: &Told,
        who: Option<String>,
        told: Option<&SeatConversation>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = format!("{}-{}", key.0.0, key.0.1);
        let mut head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(TAB_GAP))
            .child(kit::label(
                t,
                who.map_or_else(|| "What it did".to_owned(), |who| format!("What {who} did")),
            ));
        let Some(told) = told else {
            return head;
        };
        head = head.child(div().flex_1());
        if told.said.iter().any(|s| !s.actions.is_empty()) {
            let all = self.run.conversations.all.contains(key);
            let key = key.clone();
            head = head.child(
                pane::act(
                    t,
                    SharedString::from(format!("run-conversation-all-{id}")),
                    if all { "Fold all" } else { "Unfold all" },
                )
                .debug_selector({
                    let id = id.clone();
                    move || format!("run-conversation-all-{id}")
                })
                .tooltip(kit::tip(if all {
                    "Show only what it said"
                } else {
                    "Show every action under what it said"
                }))
                .on_click(cx.listener(move |page, _, _, cx| {
                    let folds = &mut page.run.conversations;
                    if !folds.all.remove(&key) {
                        folds.all.insert(key.clone());
                    }
                    folds.unfolded.retain(|(told, _)| told != &key);
                    folds.runs.retain(|(told, _, _)| told != &key);
                    cx.notify();
                })),
            );
        }
        let Some(node) = self.files_node(told) else {
            return head;
        };
        for (index, file) in told.files.iter().enumerate() {
            let words = if told.files.len() == 1 {
                "Conversation".to_owned()
            } else {
                format!("Conversation {}", index + 1)
            };
            let (node, path) = (node.clone(), file.clone());
            head = head.child(
                pane::act(
                    t,
                    SharedString::from(format!("run-conversation-raw-{id}-{index}")),
                    words,
                )
                .debug_selector({
                    let id = id.clone();
                    move || format!("run-conversation-raw-{id}-{index}")
                })
                .tooltip(kit::tip(format!(
                    "The whole conversation as the harness wrote it: {file}"
                )))
                .on_click(cx.listener(move |page, _, _, cx| page.open_beside(&node, &path, cx))),
            );
        }
        head
    }

    /// One thing said: its time and words, then its actions, folded to a
    /// line until opened.
    fn said_view(
        &self,
        t: &Theme,
        key: &Told,
        told: &SeatConversation,
        index: usize,
        said: &Said,
        cx: &mut Context<Self>,
    ) -> Div {
        let conversations = &self.run.conversations;
        let all = conversations.all.contains(key);
        let open = all || conversations.unfolded.contains(&(key.clone(), index));
        let mut view = div().flex().flex_col().gap(px(EDGE));
        if !said.text.is_empty() {
            let words = if said.by == Speaker::Agent {
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(t.ty.reading)
                    .text_size(px(size::TEXT))
                    .text_color(t.text)
                    .child(said.text.clone())
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(size::SMALL))
                    .text_color(t.text2)
                    .line_clamp(3)
                    // On a few lines however many it had.
                    .child(format!(
                        "Sent: {}",
                        said.text.split_whitespace().collect::<Vec<_>>().join(" ")
                    ))
            };
            // The time stands by the first line of what was said.
            view = view.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(TAB_GAP))
                    .child(time_column(t, said.at_ms))
                    .child(words),
            );
        }
        if said.actions.is_empty() {
            return view;
        }
        let id = format!("{}-{}-{}-{index}", key.0.0, key.0.1, key.1);
        if !all {
            let fold = (key.clone(), index);
            view = view.child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(TAB_GAP))
                    .child(div().flex_none().w(px(TIME_W)))
                    .child(
                        pane::act(
                            t,
                            SharedString::from(format!("run-conversation-fold-{id}")),
                            told::folded(said),
                        )
                        .debug_selector({
                            let id = id.clone();
                            move || format!("run-conversation-fold-{id}")
                        })
                        .px_0()
                        .tooltip(kit::tip(if open { "Fold them" } else { "Show them" }))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            let folds = &mut page.run.conversations.unfolded;
                            if !folds.remove(&fold) {
                                folds.insert(fold.clone());
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        if !open {
            return view;
        }
        for (first, count) in told::runs(&said.actions) {
            if count == 1 {
                view = view.child(self.action_view(t, key, told, index, first, cx));
                continue;
            }
            let run = (key.clone(), index, first);
            let shown = all || conversations.runs.contains(&run);
            let actions = &said.actions[first..first + count];
            if !all {
                view = view.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(TAB_GAP))
                        .text_size(px(size::SMALL))
                        .child(time_column(t, actions[0].at_ms))
                        .child(
                            div().flex_1().min_w_0().truncate().child(
                                kit::link(
                                    t,
                                    SharedString::from(format!(
                                        "run-conversation-run-{id}-{first}"
                                    )),
                                    told::run_line(actions),
                                    t.text2,
                                )
                                .debug_selector({
                                    let id = id.clone();
                                    move || format!("run-conversation-run-{id}-{first}")
                                })
                                .tooltip(kit::tip(if shown {
                                    "Fold them into this line"
                                } else {
                                    "Show each of them"
                                }))
                                .on_click(cx.listener(
                                    move |page, _, _, cx| {
                                        let runs = &mut page.run.conversations.runs;
                                        if !runs.remove(&run) {
                                            runs.insert(run.clone());
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                );
            }
            if shown {
                for n in first..first + count {
                    view = view.child(self.action_view(t, key, told, index, n, cx));
                }
            }
        }
        view
    }

    /// One action: its time, the tool, what it acted on (a file opens
    /// beside), how long it took, whether it failed, and its change, which
    /// opens in place under it.
    fn action_view(
        &self,
        t: &Theme,
        key: &Told,
        told: &SeatConversation,
        index: usize,
        n: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let action: &Action = &told.said[index].actions[n];
        let id = format!("{}-{}-{}-{index}-{n}", key.0.0, key.0.1, key.1);
        let ink = if action.failed { t.error } else { t.text2 };
        let target: AnyElement = match self.files_node(told) {
            Some(node) if !action.path.is_empty() => {
                let path = action.path.clone();
                kit::link(
                    t,
                    SharedString::from(format!("run-conversation-file-{id}")),
                    action.target.clone(),
                    ink,
                )
                .debug_selector({
                    let id = id.clone();
                    move || format!("run-conversation-file-{id}")
                })
                .tooltip(kit::tip(format!("Open {} beside", action.path)))
                .on_click(cx.listener(move |page, _, _, cx| page.open_beside(&node, &path, cx)))
                .into_any_element()
            }
            _ => div()
                .id(SharedString::from(format!("run-conversation-action-{id}")))
                .tooltip(kit::tip(action.target.clone()))
                .child(action.target.clone())
                .into_any_element(),
        };
        let mut line = div()
            .flex()
            .items_baseline()
            .gap(px(TAB_GAP))
            .text_size(px(size::SMALL))
            .child(time_column(t, action.at_ms))
            .child(
                div()
                    .flex_none()
                    .text_color(ink)
                    .child(told::tool_words(action)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink)
                    .child(target),
            );
        if let Some(took) = told::took(action) {
            line = line.child(div().flex_none().text_color(t.dim).child(took));
        }
        if action.failed {
            line = line.child(div().flex_none().text_color(t.error).child("failed"));
        }
        let change = (key.clone(), index, n);
        let shown = self.run.conversations.changes.contains(&change);
        if !action.diff.is_empty() {
            line = line.child(
                kit::link(
                    t,
                    SharedString::from(format!("run-conversation-change-{id}")),
                    if shown { "Hide change" } else { "Change" },
                    t.text2,
                )
                .debug_selector({
                    let id = id.clone();
                    move || format!("run-conversation-change-{id}")
                })
                .flex_none()
                .tooltip(kit::tip(if shown {
                    "Fold the change away"
                } else {
                    "What it changed in the file, here"
                }))
                .on_click(cx.listener(move |page, _, _, cx| {
                    let changes = &mut page.run.conversations.changes;
                    if !changes.remove(&change) {
                        changes.insert(change.clone());
                    }
                    cx.notify();
                })),
            );
        }
        let mut view = div().flex().flex_col().gap(px(EDGE)).child(line);
        if shown {
            view = view.child(change_view(t, &action.diff));
        }
        view
    }
}

/// The clock time beside a line, in its column.
fn time_column(t: &Theme, at_ms: u64) -> Div {
    div()
        .flex_none()
        .w(px(TIME_W))
        .text_size(px(size::SMALL))
        .text_color(t.dim)
        .child(ahjo_app_kit::clock::hhmm(at_ms))
}

/// A change's lines, removed and added in their colours, under the action
/// that made it.
fn change_view(t: &Theme, diff: &str) -> Div {
    let mut view = div()
        .ml(px(TIME_W + TAB_GAP))
        .p(px(EDGE))
        .flex()
        .flex_col()
        .rounded(px(EDGE))
        .border_1()
        .border_color(t.divider)
        .bg(t.surface)
        .font_family(FAMILY)
        .text_size(px(size::SMALL));
    for line in diff.lines() {
        let colour = match told::change_of(line) {
            Change::Removed => t.error,
            Change::Added => t.pass,
            Change::Place => t.dim,
            Change::Kept => t.text2,
        };
        view = view.child(div().min_w_0().truncate().text_color(colour).child(
            if line.is_empty() {
                " ".to_owned()
            } else {
                line.to_owned()
            },
        ));
    }
    view
}

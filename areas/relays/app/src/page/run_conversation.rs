//! What a seat's agent did, in the step's panel once its session has
//! closed: read from its harness's own conversation on the node, its words
//! in order with the actions it took folded under each, for the attempt
//! the panel shows, and the raw conversation a click away in Files.
use super::*;
use crate::store::conversation as told;
use crate::store::seats::{self, State};
use ahjo_app_kit::theme::Theme;
use ahjo_relays_contract::{
    Said, SeatConversation,
    run_commands::{RunConversation, RunConversationShown},
};
use gpui::SharedString;
use std::collections::{BTreeMap, BTreeSet};

/// The clock's column beside each thing said.
const TIME_W: f32 = 40.;

/// A seat of a step: `(step, seat)`.
type SeatOf = (String, String);

/// One seat's conversation as last read.
enum Read {
    Asking,
    /// What the node told, and the run's event count when it was asked.
    Told(Box<SeatConversation>, usize),
    Failed(String),
}

/// The open step's closed seats: what each did in an attempt, and which
/// actions are unfolded.
#[derive(Default)]
pub(super) struct Conversations {
    read: BTreeMap<(SeatOf, Option<i64>), Read>,
    /// Folded lines opened: seat, attempt and the place of what was said.
    unfolded: BTreeSet<(SeatOf, i64, usize)>,
    /// Seats whose every action shows.
    all: BTreeSet<(SeatOf, i64)>,
}

impl RelaysPage {
    /// The attempt step `step`'s panel shows, once its attempts are read;
    /// before, the node tells the seat's last.
    fn panel_attempt(&self, step: &str) -> Option<i64> {
        let attempts = self.run.attempts.as_ref()?;
        let step_attempts = attempts.steps.iter().find(|s| s.step_id == step)?;
        self.shown_attempt(step, step_attempts).map(|a| a.attempt)
    }

    /// The seats of step `step` whose session has closed and that sat in
    /// the attempt its panel shows.
    pub(super) fn told_seats(&self, step: &str) -> Vec<String> {
        let Some(run) = self.selected_run() else {
            return vec![];
        };
        let shown = self.run.attempts.as_ref().and_then(|all| {
            let at = all.steps.iter().find(|s| s.step_id == step)?;
            self.shown_attempt(step, at)
        });
        let mut closed: Vec<String> = vec![];
        for sat in seats::seats(run).into_iter().rev() {
            if sat.step != step || closed.contains(&sat.seat) {
                continue;
            }
            let sat_in_shown = shown.is_none_or(|a| a.seats.iter().any(|s| s.seat_id == sat.seat));
            if sat.state != State::Live && sat_in_shown {
                closed.push(sat.seat);
            }
        }
        closed.reverse();
        closed
    }

    /// Reads what the open step's closed seats did in the attempt its
    /// panel shows, once for a finished run, and again as a run still
    /// going moves on.
    pub(super) fn read_conversations(&mut self, cx: &mut Context<Self>) {
        let (Some(step), Some(run)) = (self.run.inspect.clone(), self.selected_run()) else {
            return;
        };
        let (run_id, count, ended) = (run.run_id.clone(), run.event_count, run.r#final);
        let attempt = self.panel_attempt(&step);
        for seat in self.told_seats(&step) {
            let key = ((step.clone(), seat), attempt);
            let stale = match self.run.conversations.read.get(&key) {
                None | Some(Read::Failed(_)) => true,
                Some(Read::Asking) => false,
                Some(Read::Told(_, at)) => !ended && *at < count,
            };
            if stale {
                self.read_conversation(&run_id, key, count, cx);
            }
        }
    }

    fn read_conversation(
        &mut self,
        run: &str,
        key: (SeatOf, Option<i64>),
        count: usize,
        cx: &mut Context<Self>,
    ) {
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
            RunConversation {
                run: run.to_owned(),
                step,
                seat: Some(seat),
                attempt,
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
                    Ok(RunConversationShown { conversation, .. }) => {
                        Read::Told(Box::new(conversation), count)
                    }
                    Err(error) => Read::Failed(error.message),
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
        let read = self
            .run
            .conversations
            .read
            .get(&(of.clone(), self.panel_attempt(step)));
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
        let told = match read {
            Some(Read::Told(told, _)) => Some(told.as_ref()),
            _ => None,
        };
        part = part.child(self.conversation_head(t, &of, who, told, cx));
        let Some(told) = told else {
            let (words, colour) = match read {
                Some(Read::Failed(error)) => {
                    (format!("Its conversation did not read: {error}"), t.error)
                }
                _ => ("Reading its conversation…".to_owned(), t.dim),
            };
            return part.child(
                div()
                    .text_size(px(size::SMALL))
                    .text_color(colour)
                    .child(words),
            );
        };
        if !told.missing.is_empty() {
            part = part.child(
                div()
                    .text_size(px(size::SMALL))
                    .text_color(t.dim)
                    .child(told.missing.clone()),
            );
        } else if told.said.is_empty() {
            part = part.child(
                div()
                    .text_size(px(size::SMALL))
                    .text_color(t.dim)
                    .child("Nothing was said in this attempt."),
            );
        }
        let all = self
            .run
            .conversations
            .all
            .contains(&(of.clone(), told.attempt));
        for (index, said) in told.said.iter().enumerate() {
            let open = all
                || self
                    .run
                    .conversations
                    .unfolded
                    .contains(&(of.clone(), told.attempt, index));
            part = part.child(self.said_view(t, &of, told.attempt, index, said, open, cx));
        }
        if told.truncated {
            part = part.child(
                div()
                    .text_size(px(size::SMALL))
                    .text_color(t.dim)
                    .child("The rest is too long to tell here; open the conversation."),
            );
        }
        part
    }

    /// "What it did", Unfold all, and the conversation itself in Files.
    fn conversation_head(
        &self,
        t: &Theme,
        of: &SeatOf,
        who: Option<String>,
        told: Option<&SeatConversation>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = format!("{}-{}", of.0, of.1);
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
            let key = (of.clone(), told.attempt);
            let all = self.run.conversations.all.contains(&key);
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
                    folds
                        .unfolded
                        .retain(|(of, attempt, _)| (of, attempt) != (&key.0, &key.1));
                    cx.notify();
                })),
            );
        }
        let node = self.state.selected.as_ref().map(|(node, _)| node.clone());
        for (index, file) in told.files.iter().enumerate() {
            let Some(node) = node.clone() else {
                break;
            };
            let words = if told.files.len() == 1 {
                "Conversation".to_owned()
            } else {
                format!("Conversation {}", index + 1)
            };
            let path = file.clone();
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

    /// One thing said, by the agent in the reading face or to it in a
    /// smaller one, with its actions folded under it.
    #[allow(clippy::too_many_arguments)]
    fn said_view(
        &self,
        t: &Theme,
        of: &SeatOf,
        attempt: i64,
        index: usize,
        said: &Said,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        // The attempt above says the day; a line says its time of day.
        let clock = |at: &str| {
            told::ms(at)
                .map(ahjo_app_kit::clock::hhmm)
                .unwrap_or_default()
        };
        let time = |at: &str| {
            div()
                .flex_none()
                .w(px(TIME_W))
                .text_size(px(size::SMALL))
                .text_color(t.dim)
                .child(clock(at))
        };
        let mut view = div().flex().flex_col().gap(px(EDGE));
        if !said.text.is_empty() {
            let words = if said.by == "agent" {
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
                    .child(time(&said.at))
                    .child(words),
            );
        }
        if said.actions.is_empty() {
            return view;
        }
        let id = format!("{}-{}-{attempt}-{index}", of.0, of.1);
        let key = (of.clone(), attempt, index);
        let all = self.run.conversations.all.contains(&(of.clone(), attempt));
        let mut fold = div()
            .flex()
            .items_baseline()
            .gap(px(TAB_GAP))
            .child(div().flex_none().w(px(TIME_W)));
        if !all {
            fold = fold.child(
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
                    if !folds.remove(&key) {
                        folds.insert(key.clone());
                    }
                    cx.notify();
                })),
            );
            view = view.child(fold);
        }
        if !open {
            return view;
        }
        for (n, action) in said.actions.iter().enumerate() {
            let words = told::action_line(action);
            let mut line = div()
                .id(SharedString::from(format!(
                    "run-conversation-action-{id}-{n}"
                )))
                .tooltip(kit::tip(words.clone()))
                .flex()
                .items_baseline()
                .gap(px(TAB_GAP))
                .text_size(px(size::SMALL))
                .child(time(&action.at))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(if action.failed { t.error } else { t.text2 })
                        .child(words),
                );
            if let Some(took) = told::took(action) {
                line = line.child(div().flex_none().text_color(t.dim).child(took));
            }
            if action.failed {
                line = line.child(div().flex_none().text_color(t.error).child("failed"));
            }
            view = view.child(line);
        }
        view
    }
}

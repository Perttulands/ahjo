//! A relay's head over its board, and Flow: the relay as defined,
//! read top to bottom, in the panel beside the board.
use super::*;
use ahjo_app_kit::menu::MenuRow;
use ahjo_app_kit::theme::Theme;
use ahjo_app_kit::widgets::pane::{self, Col};
use ahjo_relays_contract::{ON_RELAY, Relay};
use gpui::{AnyElement, SharedString};

/// Runs listed under a relay; the rest are in the list's filter.
const RUNS_SHOWN: usize = 20;
const RUN_NO_W: f32 = 48.;
const OUTCOME_W: f32 = 100.;
const WHEN_W: f32 = 110.;
/// The least of the relay's name a narrow head keeps beside its actions.
const NAME_LEAST: f32 = 96.;

/// What the relay's head measured as it was last drawn: its width, its
/// actions' together, and each action that can go into its menu.
#[derive(Default)]
pub(super) struct HeadMeasure {
    width: f32,
    actions: f32,
    each: std::collections::HashMap<&'static str, f32>,
    /// The actions in [`FOLDS`] that were drawn in the head.
    drawn: Vec<&'static str>,
}

pub(super) type HeadRoom = std::rc::Rc<std::cell::RefCell<HeadMeasure>>;

/// The actions that go into the head's menu when it is narrow, the last
/// first: Activity, then Redo and Undo, then adding.
const FOLDS: [&str; 5] = ["relay-flow", "redo", "undo", "new-step", "new-input"];

/// Which of `shown` (ids in [`FOLDS`]) stay in a head `measure` says is
/// that wide; the rest go into its menu.
fn kept(measure: &HeadMeasure, shown: &[&'static str]) -> Vec<&'static str> {
    if measure.width <= 0. {
        return shown.to_vec();
    }
    let gap = size::HEAD_GAP;
    let width = |id: &str| measure.each.get(id).copied().unwrap_or(0.);
    // What stays whatever the room: Start and the menu.
    let fixed = measure.actions - measure.drawn.iter().map(|id| width(id) + gap).sum::<f32>();
    let room = measure.width - 2. * size::HEAD_PAD - NAME_LEAST - gap - fixed;
    let mut used: f32 = shown.iter().map(|id| width(id) + gap).sum();
    let mut kept = shown.to_vec();
    for id in FOLDS {
        if used <= room {
            break;
        }
        if let Some(at) = kept.iter().position(|k| *k == id) {
            kept.remove(at);
            used -= width(id) + gap;
        }
    }
    kept
}

/// Records a width in the head's measure as `set` puts it, which says
/// whether it changed, and draws again when it did.
fn record(
    room: HeadRoom,
    set: impl Fn(&mut HeadMeasure, f32) -> bool + 'static,
) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, cx| {
            if set(&mut room.borrow_mut(), f32::from(bounds.size.width)) {
                // A refresh asked for while drawing is dropped, so ask after it.
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

fn changed(slot: &mut f32, width: f32) -> bool {
    let changed = (*slot - width).abs() > 0.5;
    *slot = width;
    changed
}

impl RelaysPage {
    /// What an empty relay says in Flow and on the canvas: how to begin.
    pub(super) fn empty_relay(
        &self,
        t: &Theme,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = format!("{selector}-input");
        card(t)
            .debug_selector(move || selector.into())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("This relay is empty"),
            )
            .child(div().text_color(t.text2).child(
                "Start with an Input: what you hand the relay when you run it. \
                 Then add a step with the + on its card, and an End where the work is done.",
            ))
            .child(
                div().flex().gap(px(TAB_GAP)).child(
                    kit::button(
                        t,
                        SharedString::from(button.clone()),
                        "Add the Input",
                        Kind::Primary,
                    )
                    .debug_selector(move || button.clone())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.add_card(board::Kind::Input, cx);
                    })),
                ),
            )
    }

    /// Flow: the relay as defined, read top to bottom: what it asks for
    /// and gives back, its steps and who does each, then its runs.
    pub(super) fn relay_flow(&self, t: &Theme, relay: &Relay, cx: &mut Context<Self>) -> Div {
        if relay.input_cards.is_empty() && relay.steps.is_empty() {
            return pane::empty(t, "Nothing in this relay yet.", None)
                .debug_selector(|| "flow-empty".into());
        }
        let flow = flow::build(relay);
        let mut body = div().flex().flex_col().gap(px(size::SECTION_GAP));
        body = body.child(self.intent(t, relay, cx));
        let mut about = div().flex().flex_col();
        for card in &relay.input_cards {
            let selector = format!("flow-input-{}", card.id);
            let mut lines = div()
                .flex()
                .flex_col()
                .debug_selector(move || selector.clone());
            if !card.goal.trim().is_empty() {
                lines = lines.child(
                    div()
                        .pb(px(size::HEAD_GAP))
                        .text_color(t.text2)
                        .child(card.goal.trim().to_owned()),
                );
            }
            let asks = card
                .inputs
                .iter()
                .map(|value| {
                    let mut words = value.name.clone();
                    if !value.required {
                        words.push_str(" (optional)");
                    }
                    if value.kind.effective() != ahjo_relays_contract::PortKind::Text {
                        words.push_str(&format!(", a {}", value.kind));
                    }
                    if !value.description.is_empty() {
                        words.push_str(&format!(": {}", value.description));
                    }
                    words
                })
                .collect::<Vec<_>>();
            lines = lines.child(pane::line(
                t,
                "Asks for",
                if asks.is_empty() {
                    // A run of a relay that declares no inputs is given a brief.
                    "a brief".to_owned()
                } else {
                    asks.join("; ")
                },
            ));
            let gives = card
                .outputs
                .iter()
                .map(|value| {
                    let from = value
                        .from
                        .split_once(':')
                        .map(|(step, _)| format!(" from {}", relay.card_name(step)))
                        .unwrap_or_else(|| " (not wired yet)".into());
                    let kind = if value.kind.effective() == ahjo_relays_contract::PortKind::Text {
                        String::new()
                    } else {
                        format!(", a {}", value.kind)
                    };
                    format!("{}{kind}{from}", value.name)
                })
                .collect::<Vec<_>>();
            lines = lines.child(pane::line(
                t,
                "Gives back",
                if gives.is_empty() {
                    "nothing declared".to_owned()
                } else {
                    gives.join("; ")
                },
            ));
            if super::canvas::asks_you(relay) {
                lines = lines.child(pane::line(t, "Asks you", "at its gates"));
            }
            lines = lines
                .children(self.limits_on(t, relay, &card.id, cx))
                .child(div().flex().child(self.comment_act(t, &card.id, cx)))
                .children(self.flow_comments(t, &card.id, cx))
                .children(self.flow_wire_comments(t, relay, &card.id, cx));
            about = about.child(lines);
        }
        body = body.child(about);
        let mut steps = pane::section(t, "Steps");
        for step in flow.sections.iter().flat_map(|s| &s.steps) {
            steps = steps.child(self.step_block(t, relay, step, cx));
        }
        body = body.child(steps);
        if !relay.ends.is_empty() {
            let mut ends = pane::section(t, "Ends");
            for end in &relay.ends {
                ends = ends.child(
                    div()
                        .flex()
                        .flex_col()
                        .pb(px(size::HEAD_GAP))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(size::HEAD_GAP))
                                .child(pane::cell({
                                    let name = relay.card_name(&end.id);
                                    if name.eq_ignore_ascii_case(end.outcome.as_str()) {
                                        name.to_owned()
                                    } else {
                                        format!("{name} ({})", end.outcome)
                                    }
                                }))
                                .child(self.comment_act(t, &end.id, cx)),
                        )
                        .children(self.flow_comments(t, &end.id, cx)),
                );
            }
            body = body.child(ends);
        }
        body = body.children(self.relay_runs(t, cx));
        body
    }

    /// The relay's head over its board: its name, Start (or what it still
    /// lacks), adding a step, undo and redo, Flow, and the rest in a menu.
    pub(super) fn relay_head(
        &self,
        t: &Theme,
        relay: &Relay,
        flow_shown: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = if relay.title.trim().is_empty() {
            relay.slug.clone()
        } else {
            relay.title.clone()
        };
        // Start stays while its form is open beside it.
        let ready = self.relay_run_ready() || (self.run.starting && self.run.selected.is_none());
        let complete = self.validation_complete();
        let busy = self.writing;
        // An empty relay's board already says how to begin.
        let empty = relay.input_cards.is_empty() && relay.steps.is_empty();
        // Start only when it can run; until then, how much it still lacks,
        // listed under the board.
        let start = if ready {
            // Where it stands is kept: a start asked for from another page
            // opens its form beside it.
            let at = self.run.start_button.clone();
            kit::button(t, "prepare-run", "Start", Kind::Primary)
                .debug_selector(|| "prepare-run".into())
                .tooltip(kit::tip("Give it what it asks for and set it off"))
                .child(
                    div().absolute().inset_0().child(
                        gpui::canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| {})
                            .size_full(),
                    ),
                )
                .on_click(cx.listener(|p, _, window, cx| {
                    p.run.start_at = Some(Spot::here(window, cx));
                    p.prepare_run(cx)
                }))
                .into_any_element()
        } else {
            let todo = self.todo(relay).len();
            if complete && todo > 0 && !empty {
                // The list itself only when asked for: the count says enough.
                pane::act(t, "relay-todo", format!("{todo} to do before it can run"))
                    .debug_selector(|| "relay-todo".into())
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.todo_open = !p.todo_open;
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div().into_any_element()
            }
        };
        let failed = self.validation_failed();
        // What a narrow head has no room for goes into its menu (FOLDS),
        // so no action's words are cut off at the window's edge.
        let room = self.head_room.clone();
        let mut shown = Vec::new();
        if relay.input_cards.is_empty() {
            shown.push("new-input");
        }
        shown.push("new-step");
        if self.history.can_undo() {
            shown.push("undo");
        }
        if self.history.can_redo() {
            shown.push("redo");
        }
        shown.push("relay-flow");
        let keep = kept(&room.borrow(), &shown);
        room.borrow_mut().drawn.clone_from(&keep);
        let folded: Vec<&'static str> = shown.into_iter().filter(|id| !keep.contains(id)).collect();
        let measured = |id: &'static str, act: gpui::Stateful<Div>| {
            act.relative().child(record(room.clone(), move |m, w| {
                changed(m.each.entry(id).or_default(), w)
            }))
        };
        let add = |id: &'static str, text: &'static str, kind: board::Kind| {
            measured(
                id,
                pane::act(t, id, text)
                    .debug_selector(move || id.into())
                    .on_click(cx.listener(move |p, _, _, cx| p.add_card(kind, cx))),
            )
        };
        let flow_label = if flow_shown {
            "Hide activity"
        } else {
            "Activity"
        };
        let actions = div()
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .gap(px(size::HEAD_GAP))
            .child(record(room.clone(), |m, w| changed(&mut m.actions, w)))
            .child(
                div()
                    .debug_selector(move || {
                        if ready {
                            "relay-run-ready".into()
                        } else {
                            "relay-run-quiet".into()
                        }
                    })
                    .child(start),
            )
            .when(keep.contains(&"new-input"), |d| {
                d.child(add("new-input", "Add input", board::Kind::Input))
            })
            .when(keep.contains(&"new-step"), |d| {
                d.child(add("new-step", "Add step", board::Kind::Step))
            })
            // Undo and Redo only when there is something to undo or redo.
            .when(keep.contains(&"undo"), |d| {
                d.child(measured(
                    "undo",
                    pane::act(t, "undo", "Undo")
                        .debug_selector(move || {
                            if busy {
                                "undo-busy".into()
                            } else {
                                "undo".into()
                            }
                        })
                        .on_click(cx.listener(|p, _, _, cx| p.undo(false, cx))),
                ))
            })
            .when(keep.contains(&"redo"), |d| {
                d.child(measured(
                    "redo",
                    pane::act(t, "redo", "Redo")
                        .debug_selector(move || {
                            if busy {
                                "redo-busy".into()
                            } else {
                                "redo".into()
                            }
                        })
                        .on_click(cx.listener(|p, _, _, cx| p.undo(true, cx))),
                ))
            })
            .when(keep.contains(&"relay-flow"), |d| {
                d.child(measured(
                    "relay-flow",
                    pane::act(t, "relay-flow", flow_label)
                        .debug_selector(|| "relay-flow".into())
                        .tooltip(kit::tip(
                            "What it is for, who changed what, and the comments",
                        ))
                        .on_click(cx.listener(move |p, _, _, cx| p.toggle_flow(flow_shown, cx))),
                ))
            });
        pane::head(t)
            .relative()
            .child(record(room.clone(), |m, w| changed(&mut m.width, w)))
            .child(
                self.relay_title(t, title)
                    .child(div().debug_selector(move || {
                        if complete {
                            "relay-validation-complete".into()
                        } else {
                            "relay-validation-pending".into()
                        }
                    }))
                    .child(div().debug_selector(move || {
                        if busy {
                            "board-busy".into()
                        } else {
                            "board-ready".into()
                        }
                    })),
            )
            .child(
                actions.child(
                // Gates, limits, ends and comments on the relay are rarer than
                // steps; renaming and deleting rarer still.
                pane::act(t, "relay-more", "…")
                    .debug_selector(|| "relay-more".into())
                    .tooltip(kit::tip(
                        "Add a gate, a limit or an end, comment on the relay, rename or delete it",
                    ))
                    .on_click(cx.listener(move |p, e: &gpui::ClickEvent, _, cx| {
                        let page = cx.entity().downgrade();
                        let add = |label: &'static str, kind: board::Kind| {
                            let page = page.clone();
                            MenuRow::new(label, move |_, cx| {
                                let _ = page.update(cx, |p, cx| p.add_card(kind, cx));
                            })
                        };
                        // First what the head had no room for, as it says it.
                        let mut rows: Vec<MenuRow> = folded
                            .iter()
                            .map(|id| {
                                let page = page.clone();
                                let label = match *id {
                                    "new-input" => "Add input",
                                    "new-step" => "Add step",
                                    "undo" => "Undo",
                                    "redo" => "Redo",
                                    _ => flow_label,
                                };
                                let id = *id;
                                MenuRow::new(label, move |_, cx| {
                                    let _ = page.update(cx, |p, cx| match id {
                                        "new-input" => p.add_card(board::Kind::Input, cx),
                                        "new-step" => p.add_card(board::Kind::Step, cx),
                                        "undo" => p.undo(false, cx),
                                        "redo" => p.undo(true, cx),
                                        _ => p.toggle_flow(flow_shown, cx),
                                    });
                                })
                            })
                            .collect();
                        rows.extend([
                            add("Add gate", board::Kind::Gate),
                            add("Add limit", board::Kind::Limit),
                            add("Add end", board::Kind::End),
                        ]);
                        let arrange = page.clone();
                        rows.push(MenuRow::new("Arrange", move |_, cx| {
                            let _ = arrange.update(cx, |p, cx| p.arrange(cx));
                        }));
                        let words = page.clone();
                        let flow_words = p.flow_words;
                        rows.push(MenuRow::new(
                            if flow_words {
                                "Show activity"
                            } else {
                                "Show Flow"
                            },
                            move |_, cx| {
                                let _ = words.update(cx, |p, cx| {
                                    p.flow_words = !flow_words;
                                    // Shown if hidden; otherwise the panel
                                    // keeps following the window's room.
                                    if !flow_shown {
                                        p.flow_open = Some(true);
                                    }
                                    cx.notify();
                                });
                            },
                        ));
                        let reply = page.clone();
                        rows.push(MenuRow::new("Comment on the relay", move |window, cx| {
                            let _ = reply.update(cx, |p, cx| p.write_relay_comment(window, cx));
                        }));
                        if failed {
                            let page = page.clone();
                            rows.push(MenuRow::new("Check again", move |_, cx| {
                                let _ = page.update(cx, |p, cx| {
                                    p.validation.clear();
                                    p.sync_validation(cx);
                                    cx.notify();
                                });
                            }));
                        }
                        let rename = page.clone();
                        rows.push(MenuRow::new("Rename…", move |window, cx| {
                            let _ = rename.update(cx, |p, cx| p.open_relay_rename(window, cx));
                        }));
                        let at = Spot::at(e.position(), cx);
                        rows.push(MenuRow::new("Delete…", move |window, cx| {
                            let _ = page.update(cx, |p, cx| p.open_relay_archive(at, window, cx));
                        }));
                        p.host.menu(rows, e.position(), cx);
                    })),
                ),
            )
    }

    /// Shows Activity beside the board, or hides it.
    fn toggle_flow(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.flow_open = Some(!shown);
        self.canvas.room_changed();
        // A step open in the editor gives way to Flow.
        if !shown && self.unsaved(cx).is_none() {
            self.editor = None;
        }
        cx.notify();
    }

    /// One step as read: its number and name, who does it, its brief, and
    /// where it goes next.
    fn step_block(
        &self,
        t: &Theme,
        relay: &Relay,
        step: &flow::FlowStep,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = step.id.clone();
        let selector = format!("flow-step-{id}");
        let edit_selector = format!("flow-edit-{id}");
        // A step asked for by name stands out, marked as on the canvas.
        let revealed = self.reveal_card.as_deref() == Some(step.id.as_str());
        // Chosen here or on the board: marked on both.
        let chosen = self.flow_focus.as_deref() == Some(step.id.as_str());
        let marker = format!("relay-reveal-{id}");
        let chosen_marker = format!("flow-chosen-{id}");
        let places = self.flow_places.clone();
        let place = step.id.clone();
        let title_id = step.id.clone();
        let mut block = div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .relative()
            .flex()
            .flex_col()
            .pb(px(size::PAD))
            // Where the step stands, for the board to scroll Flow to it.
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        places
                            .borrow_mut()
                            .insert(place.clone(), f32::from(bounds.origin.y));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when(revealed, |d| {
                d.child(div().debug_selector(move || marker.clone()))
                    .border_l_2()
                    .border_color(t.accent)
                    .pl(px(size::ROW_PAD))
            })
            .when(chosen && !revealed, |d| {
                d.child(div().debug_selector(move || chosen_marker.clone()))
                    .border_l_2()
                    .border_color(t.accent)
                    .pl(px(size::ROW_PAD))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(size::HEAD_GAP))
                    .min_h(px(size::ROW))
                    .child(
                        pane::cell(format!("{}  {}", step.number, relay.card_name(&step.id)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .id(SharedString::from(format!("flow-title-{title_id}")))
                            .debug_selector({
                                let selector = format!("flow-title-{title_id}");
                                move || selector
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.choose_in_flow(&title_id, false, cx)
                            })),
                    )
                    .child(
                        pane::act(t, SharedString::from(edit_selector.clone()), "Edit")
                            .debug_selector(move || edit_selector.clone())
                            .on_click(cx.listener(move |page, _, _, cx| page.edit_step(&id, cx))),
                    )
                    .child(self.comment_act(t, &step.id, cx)),
            );
        // The lines under a step's title, at text size in the secondary
        // colour: who does it, where it leads, what decides. The brief is
        // what the step is, so it reads in the text colour.
        let sub = |text: String| div().text_color(t.text2).child(text);
        let quiet = |text: String| div().text_color(t.text).child(text);
        match &step.kind {
            flow::FlowStepKind::Step { next } => {
                if let Some(step) = relay.steps.iter().find(|f| f.id == step.id) {
                    if step.is_command() {
                        block = block.child(sub(format!("Runs {}", step.command.trim())));
                    } else if step.seats.is_empty() {
                        block = block.child(
                            div()
                                .text_color(t.error)
                                .child("Nobody does this step yet."),
                        );
                    } else if step.seats.iter().all(|seat| !seat.staffed()) {
                        // A sketched step: who does it is still open.
                        block = block.child(sub("Nobody chosen to do it yet".into()));
                    } else {
                        // Who, not the session they will work in: that is
                        // the step's own detail.
                        let who = step
                            .seats
                            .iter()
                            .map(|seat| {
                                crate::store::words::who(
                                    seat,
                                    self.agents.as_ref().and_then(|catalog| {
                                        catalog.agents.iter().find(|agent| agent.id == seat.agent)
                                    }),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        block = block.child(sub(who));
                    }
                    if let Some(brief) = &step.brief
                        && !brief.goal.trim().is_empty()
                    {
                        block = block.child(
                            quiet(brief.goal.trim().to_owned())
                                .pt(px(size::LABEL_BOTTOM))
                                .line_clamp(3),
                        );
                    }
                }
                block = block.child(sub(format!("then {}", run::target_words(next))));
                block = block.children(self.flow_wire_comments(t, relay, &step.id, cx));
            }
            flow::FlowStepKind::Gate {
                deciders,
                judges,
                pass,
                fail,
            } => {
                let who = deciders
                    .iter()
                    .map(|d| match d {
                        flow::Decider::You => "you",
                        flow::Decider::Judge => "a judge",
                        flow::Decider::Code => "a check",
                    })
                    .collect::<Vec<_>>()
                    .join(" and ");
                block = block.child(sub(format!("decided by {who}")));
                if let Some(gate) = relay.gates.iter().find(|g| g.id == step.id)
                    && !gate.criterion.is_empty()
                {
                    block = block.child(quiet(gate.criterion.clone()).pt(px(size::LABEL_BOTTOM)));
                }
                for judge in judges {
                    if let Some(step) = relay.steps.iter().find(|f| &f.id == judge) {
                        block = block.child(sub(format!(
                            "judged by {}: {}",
                            relay.card_name(judge),
                            step.seats
                                .iter()
                                .map(|seat| crate::store::words::who(
                                    seat,
                                    self.agents.as_ref().and_then(|catalog| catalog
                                        .agents
                                        .iter()
                                        .find(|agent| agent.id == seat.agent))
                                ))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )));
                        block = block.children(self.flow_comments(t, judge, cx));
                    }
                }
                block = block.child(sub(format!(
                    "pass: {}; fail: {}",
                    run::target_words(pass),
                    run::target_words(fail)
                )));
                block = block.children(self.flow_wire_comments(t, relay, &step.id, cx));
            }
        }
        if step.parallel.len() > 1 {
            block = block.child(sub(format!(
                "alongside {}",
                step.parallel
                    .iter()
                    .filter(|other| **other != step.id)
                    .map(|other| relay.card_name(other))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        block = block.children(self.flow_comments(t, &step.id, cx));
        block.children(self.limits_on(t, relay, &step.id, cx))
    }

    /// The limits on a step, or on the whole relay when on its Input:
    /// what each caps and what happens then, in the colour of a stop.
    fn limits_on(
        &self,
        t: &Theme,
        relay: &Relay,
        target: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for limit in relay.limits.iter().filter(|limit| limit.scope == target) {
            out.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(size::HEAD_GAP))
                    .child(
                        div()
                            .text_color(t.needs)
                            .child(format!("Limit: {}", crate::store::words::limit_line(limit))),
                    )
                    .child(self.comment_act(t, &limit.id, cx))
                    .into_any_element(),
            );
            out.extend(self.flow_comments(t, &limit.id, cx));
        }
        out
    }

    /// What the relay is for, in the user's words, first: the
    /// relay's own comments, with a field to write them in.
    fn intent(&self, t: &Theme, relay: &Relay, cx: &mut Context<Self>) -> Div {
        let mut section = pane::section(t, "What it is for");
        let changed = (!relay.updated_at.is_empty()).then(|| {
            let when =
                crate::store::words::short_time(&relay.updated_at, time::OffsetDateTime::now_utc());
            match relay.updated_by.split_once(':') {
                Some(("agent", name)) => format!("Changed {when} by {name}"),
                _ => format!("Changed {when}"),
            }
        });
        match self.flow_comments(t, ON_RELAY, cx) {
            Some(replies) => section = section.child(replies),
            None => {
                let button = "flow-intent";
                section = section.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(size::HEAD_GAP))
                        .child(div().flex_1().min_w_0().text_color(t.text2).child(
                            "Write what you are making, as roughly as you like: an agent \
                             reads it with ahjo relay show and builds from it.",
                        ))
                        .child(
                            kit::button(t, button, "Write it", Kind::Primary)
                                .flex_none()
                                .debug_selector(move || button.into())
                                .on_click(cx.listener(|page, _, window, cx| {
                                    page.open_comments(ON_RELAY.into(), window, cx)
                                })),
                        ),
                );
            }
        }
        if self.comments_ui.open.as_deref() != Some(ON_RELAY)
            && (self.comments.as_ref()).is_some_and(|n| n.on(ON_RELAY).next().is_some())
        {
            section = section.child(div().flex().child(self.comment_act(t, ON_RELAY, cx)));
        }
        section.children(changed.map(|words| pane::meta(t, words, None)))
    }

    /// The relay's runs, newest first; each opens.
    pub(super) fn relay_runs(&self, t: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        const COLS: [Col; 4] = [
            Col::fixed("Run", RUN_NO_W),
            Col::fill("Given"),
            Col::fixed("Outcome", OUTCOME_W),
            Col::fixed("When", WHEN_W),
        ];
        let (node, slug) = self.state.selected.clone()?;
        let group = crate::store::navigator::groups(&self.state)
            .into_iter()
            .find(|g| g.node == node && g.slug == slug)?;
        if group.runs.is_empty() {
            return None;
        }
        let now = time::OffsetDateTime::now_utc();
        let mut runs = group.runs;
        runs.sort_by_key(|row| std::cmp::Reverse(row.number));
        let rows = runs
            .into_iter()
            .take(RUNS_SHOWN)
            .map(|row| {
                let colour = match row.run.status.as_str() {
                    "failed" => t.error,
                    "waiting_user" | "blocked" => t.needs,
                    _ if !row.run.r#final => t.running,
                    _ => t.text2,
                };
                let word = match row.run.status.as_str() {
                    "succeeded" => "done",
                    "canceled" => "stopped",
                    other => crate::store::words::state_word(other),
                }
                .to_owned();
                let (node, slug, id) = (
                    row.node.clone(),
                    row.run.relay_slug.clone(),
                    row.run.run_id.clone(),
                );
                let selector = format!("relay-run-{id}");
                let hover = t.accent_soft();
                pane::table_row(
                    t,
                    &COLS,
                    vec![
                        pane::cell(row.number.to_string()).into_any_element(),
                        pane::cell(row.about.clone()).into_any_element(),
                        pane::cell(word).text_color(colour).into_any_element(),
                        pane::cell(crate::store::words::short_time(&row.run.started_at, now))
                            .into_any_element(),
                    ],
                )
                .id(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.choose_run(node.clone(), slug.clone(), id.clone(), cx)
                }))
                .into_any_element()
            })
            .collect();
        Some(pane::section(t, "Runs").child(pane::table(t, &COLS, rows)))
    }
}

/// A card on the Flow view.
fn card(t: &Theme) -> Div {
    div()
        .p(px(PAD))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(t.divider)
        .bg(t.surface)
        .flex()
        .flex_col()
        .gap(px(TAB_GAP))
}

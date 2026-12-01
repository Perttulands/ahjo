//! The week across the top of the chosen prompt: every prompt's sends over the
//! last day and the next seven, one lane each, now as a line; under it, in
//! words, where two prompts reach one session within a few minutes of each
//! other. Past sends are the node's (`recent_sends`); coming ones are read from
//! each prompt's schedule as the node reads it, from its `next_send`.
//!
//! The week is worked out when the prompts or the minute change, not on every
//! draw: an every-minute prompt alone is ten thousand sends.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use ahjo_app_kit::theme::{Theme, size};
use ahjo_app_kit::widgets::{kit, pane};
use ahjo_scheduled_contract::{SUCCESS, ScheduledPrompt, schedule};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, SharedString, div, prelude::*, px, relative,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::form;
use crate::page::ScheduledPage;
use crate::tokens::*;

/// How close two prompts into one session are said.
pub const CLOSE: SignedDuration = SignedDuration::from_mins(15);
/// The days ahead the week shows, after the day behind.
const AHEAD: i64 = 7;
/// A prompt that sends more often than this many times in the week is drawn
/// as a steady band, not as marks.
const MOST_MARKS: usize = 200;
/// At most this many of a steady prompt's sends are read to find where it
/// comes close to another: a week of every minute.
const MOST_RUNS: usize = 7 * 24 * 60 + 60;

/// What a mark says happened or will happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sent,
    Failed,
    Coming,
    /// Would send, but the prompt is paused.
    Paused,
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub at: Timestamp,
    pub kind: Kind,
    pub tip: String,
}

/// One prompt's lane.
#[derive(Clone, Debug)]
pub struct Lane {
    pub node: String,
    pub id: String,
    pub name: String,
    /// Why it will not send: paused, off or held.
    pub status: Option<&'static str>,
    pub marks: Vec<Mark>,
    /// Too many sends to draw one by one: from when the band starts, and
    /// what it says.
    pub steady: Option<(Timestamp, String)>,
}

/// Two prompts that reach one session close together, as often as they do
/// in the week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close {
    pub session: String,
    /// (node, id, name), the one that sends first.
    pub first: (String, String, String),
    pub second: (String, String, String),
    /// Minutes apart, where it is the same every time.
    pub apart: Option<i64>,
    /// Their times of day, where they are the same every time.
    pub times: Option<(String, String)>,
    pub count: usize,
    pub next: Timestamp,
}

pub struct Week {
    pub from: Timestamp,
    pub now: Timestamp,
    pub until: Timestamp,
    pub lanes: Vec<Lane>,
    pub close: Vec<Close>,
}

/// A send read for nearness: its prompt and sessions.
struct Coming<'a> {
    at: Timestamp,
    prompt: usize,
    sessions: &'a [String],
}

/// What the week depends on, so it is worked out again only when that
/// changes.
pub fn key(prompts: &[(&str, &ScheduledPrompt)], now: Timestamp) -> u64 {
    let mut h = DefaultHasher::new();
    now.as_second().div_euclid(60).hash(&mut h);
    for (node, t) in prompts {
        (node, &t.id, &t.name, t.paused, t.enabled, &t.held).hash(&mut h);
        (t.next_send.map(|x| x.as_second()), t.recent_sends.len()).hash(&mut h);
        t.recent_sends
            .first()
            .map(|r| (r.started_at.as_second(), &r.status))
            .hash(&mut h);
        let s = &t.schedule;
        (
            &s.kind,
            &s.expression,
            &s.timezone,
            s.every_minutes,
            &s.duration,
        )
            .hash(&mut h);
        for x in &t.targets {
            x.label().hash(&mut h);
        }
    }
    h.finish()
}

/// The week for these prompts, in the list's order.
pub fn week(prompts: &[(&str, &ScheduledPrompt)], now: Timestamp) -> Week {
    let from = now - SignedDuration::from_hours(24);
    let until = now + SignedDuration::from_hours(24 * AHEAD);
    let zone = TimeZone::system();
    let sessions: Vec<Vec<String>> = prompts
        .iter()
        .map(|(_, t)| t.targets.iter().map(|x| x.label()).collect())
        .collect();
    let mut lanes = vec![];
    let mut coming: Vec<Coming> = vec![];
    for (i, (node, prompt)) in prompts.iter().enumerate() {
        let to = sessions[i].join(", ");
        let mut marks: Vec<Mark> = prompt
            .recent_sends
            .iter()
            .filter(|r| r.started_at >= from && r.started_at <= now)
            .map(|r| {
                let ok = r.status == SUCCESS;
                Mark {
                    at: r.started_at,
                    kind: if ok { Kind::Sent } else { Kind::Failed },
                    tip: format!(
                        "{} · {} · {}",
                        day_time(r.started_at, &zone),
                        prompt.name,
                        form::result(&r.status, &r.message)
                    ),
                }
            })
            .collect();
        let status = if !prompt.held.is_empty() {
            Some("held")
        } else if !prompt.enabled {
            Some("off")
        } else if prompt.paused {
            Some("paused")
        } else {
            None
        };
        let mut steady = None;
        // A held or switched-off prompt will not send; a paused one shows
        // where it would.
        if prompt.enabled && prompt.held.is_empty() {
            let first = if prompt.paused {
                None
            } else {
                prompt.next_send
            };
            let (sends, short) =
                schedule::sends_between(&prompt.schedule, first, now, until, MOST_RUNS);
            if sends.len() > MOST_MARKS || short {
                let how = form::describe(&prompt.schedule);
                steady = sends.first().map(|at| {
                    let words = if prompt.paused {
                        format!("{how} · {} · paused", prompt.name)
                    } else {
                        format!("{how} · {} → {to}", prompt.name)
                    };
                    (*at, words)
                });
            } else {
                for at in &sends {
                    marks.push(Mark {
                        at: *at,
                        kind: if prompt.paused {
                            Kind::Paused
                        } else {
                            Kind::Coming
                        },
                        tip: if prompt.paused {
                            format!(
                                "{} · {} · paused, will not send",
                                day_time(*at, &zone),
                                prompt.name
                            )
                        } else {
                            format!("{} · {} → {to}", day_time(*at, &zone), prompt.name)
                        },
                    });
                }
            }
            if !prompt.paused {
                coming.extend(sends.into_iter().map(|at| Coming {
                    at,
                    prompt: i,
                    sessions: &sessions[i],
                }));
            }
        }
        lanes.push(Lane {
            node: node.to_string(),
            id: prompt.id.clone(),
            name: prompt.name.clone(),
            status,
            marks,
            steady,
        });
    }
    coming.sort_by_key(|c| c.at);
    let close = close_together(prompts, &coming, &zone);
    Week {
        from,
        now,
        until,
        lanes,
        close,
    }
}

/// Two different prompts reaching one session within [`CLOSE`], one line
/// for each pair of prompts and session, soonest first.
fn close_together(
    prompts: &[(&str, &ScheduledPrompt)],
    coming: &[Coming],
    zone: &TimeZone,
) -> Vec<Close> {
    struct Seen {
        first: usize,
        second: usize,
        apart: Option<i64>,
        times: Option<(String, String)>,
        /// Each prompt's sends that came close, counted once each: the
        /// rarer of the two says how often the pair does.
        sends: [std::collections::BTreeSet<Timestamp>; 2],
        next: Timestamp,
    }
    let mut seen: BTreeMap<(String, usize, usize), Seen> = BTreeMap::new();
    for (i, x) in coming.iter().enumerate() {
        for y in &coming[i + 1..] {
            if y.at.duration_since(x.at) > CLOSE {
                break;
            }
            if x.prompt == y.prompt {
                continue;
            }
            for s in x.sessions.iter().filter(|s| y.sessions.contains(s)) {
                let pair = (x.prompt.min(y.prompt), x.prompt.max(y.prompt));
                let apart = y.at.duration_since(x.at).as_mins();
                let times = (hhmm(x.at, zone), hhmm(y.at, zone));
                let e = seen
                    .entry((s.clone(), pair.0, pair.1))
                    .or_insert_with(|| Seen {
                        first: x.prompt,
                        second: y.prompt,
                        apart: Some(apart),
                        times: Some(times.clone()),
                        sends: Default::default(),
                        next: x.at,
                    });
                if e.apart != Some(apart) {
                    e.apart = None;
                }
                if e.times.as_ref() != Some(&times) {
                    e.times = None;
                }
                for c in [x, y] {
                    e.sends[usize::from(c.prompt != pair.0)].insert(c.at);
                }
            }
        }
    }
    let who = |i: usize| {
        let (node, t) = prompts[i];
        (node.to_string(), t.id.clone(), t.name.clone())
    };
    let mut out: Vec<Close> = seen
        .into_iter()
        .map(|((session, _, _), s)| Close {
            session,
            first: who(s.first),
            second: who(s.second),
            apart: s.apart,
            times: s.times,
            count: s.sends[0].len().min(s.sends[1].len()),
            next: s.next,
        })
        .collect();
    out.sort_by_key(|c| c.next);
    out
}

fn hhmm(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone()).strftime("%H:%M").to_string()
}

fn day_time(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone())
        .strftime("%a %-d %b %H:%M")
        .to_string()
}

impl Close {
    /// The sentence: who gets what, how close, how often, when next.
    pub fn words(&self) -> (String, String) {
        let (a, b) = (&self.first.2, &self.second.2);
        let how = match (self.apart, &self.times) {
            (Some(0), Some((t, _))) => format!("at the same minute ({t})"),
            (Some(0), None) => "at the same minute".to_string(),
            (Some(m), Some((t, u))) => format!("{m} min apart ({t} and {u})"),
            (Some(m), None) => format!("{m} min apart"),
            (None, _) => format!("within {} min of each other", CLOSE.as_mins()),
        };
        let often = match self.count {
            1 => "once this week".to_string(),
            n => format!("{n} times this week"),
        };
        let next = self
            .next
            .to_zoned(TimeZone::system())
            .strftime("%a %H:%M")
            .to_string();
        (
            format!("gets {a} and {b} {how}"),
            format!("{often}, next {next}"),
        )
    }
}

impl Week {
    fn frac(&self, at: Timestamp) -> f32 {
        let whole = self.until.duration_since(self.from).as_secs_f64();
        (at.duration_since(self.from).as_secs_f64() / whole).clamp(0., 1.) as f32
    }

    /// The midnights inside the week.
    fn midnights(&self) -> Vec<jiff::Zoned> {
        let zone = TimeZone::system();
        let mut day = self.from.to_zoned(zone.clone()).date();
        let mut out = vec![];
        while let Ok(next) = day.tomorrow() {
            day = next;
            let Ok(z) = day.to_zoned(zone.clone()) else {
                break;
            };
            if z.timestamp() >= self.until {
                break;
            }
            out.push(z);
        }
        out
    }
}

impl ScheduledPage {
    /// The week for the prompts as listed now, worked out again only when
    /// they or the minute changed.
    fn the_week(&self) -> std::rc::Rc<Week> {
        let now = Timestamp::now();
        let prompts = self.ordered();
        let key = key(&prompts, now);
        let mut kept = self.week.borrow_mut();
        match &*kept {
            Some((k, w)) if *k == key => w.clone(),
            _ => {
                let w = std::rc::Rc::new(week(&prompts, now));
                *kept = Some((key, w.clone()));
                w
            }
        }
    }

    /// The week's lanes and, under them, what comes close together.
    pub(crate) fn week_view(
        &self,
        t: &Theme,
        chosen: (&str, &str),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let week = self.the_week();
        let mut lanes = div()
            .debug_selector(|| "scheduled-week".into())
            .flex()
            .flex_col()
            .child(lane(div(), self.axis(t, &week), false, t));
        let mut paused = false;
        for (i, l) in week.lanes.iter().enumerate() {
            let on = chosen == (l.node.as_str(), l.id.as_str());
            paused |= l.marks.iter().any(|m| m.kind == Kind::Paused);
            let mut track = self.ground(t, &week);
            if let Some((start, words)) = &l.steady {
                let colour = if on { t.accent } else { t.chart };
                let a = week.frac(*start);
                track = track.child(
                    div()
                        .id(SharedString::from(format!("week-steady-{i}")))
                        .absolute()
                        .left(relative(a))
                        .w(relative(1. - a))
                        .top(px((WEEK_LANE - WEEK_STEADY) / 2.))
                        .h(px(WEEK_STEADY))
                        .rounded(px(WEEK_STEADY / 2.))
                        .cursor_pointer()
                        .map(|d| {
                            if l.status.is_some() {
                                d.border_1().border_color(t.dim)
                            } else {
                                d.bg(colour)
                            }
                        })
                        .tooltip(kit::tip(words.clone()))
                        .on_click(self.chooser(&l.node, &l.id, cx)),
                );
            }
            for (k, m) in l.marks.iter().enumerate() {
                track = track.child(self.mark(t, &week, l, m, on, format!("week-{i}-{k}"), cx));
            }
            let selector = format!("week-lane-{}", l.name);
            let label = div()
                .id(SharedString::from(format!("week-lane-{i}")))
                .debug_selector(move || selector)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(size::HEAD_GAP))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(size::SMALL))
                .text_color(if on { t.text } else { t.text2 })
                .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                .hover(|d| d.text_color(t.text))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(l.name.clone()),
                )
                .children(l.status.map(|s| {
                    div()
                        .flex_none()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(if s == "held" { t.error } else { t.dim })
                        .child(s)
                }))
                .on_click(self.chooser(&l.node, &l.id, cx));
            lanes = lanes.child(lane(label, track, on, t));
        }
        let mut out = pane::section(t, "Every prompt, the last day and the next seven")
            .child(lanes)
            .child(legend(t, paused));
        if !week.close.is_empty() {
            out = out.child(
                div()
                    .pt(px(size::SECTION_GAP))
                    .child(self.close_view(t, &week, chosen, cx)),
            );
        }
        out.into_any_element()
    }

    /// Where two prompts reach one session close together, in words; a line
    /// shows the other of the two.
    fn close_view(
        &self,
        t: &Theme,
        week: &Week,
        chosen: (&str, &str),
        cx: &mut Context<Self>,
    ) -> Div {
        let mut words = div().flex().flex_col();
        for (i, c) in week.close.iter().enumerate() {
            let (what, when) = c.words();
            // The line goes to the prompt not shown now.
            let to = if chosen == (c.first.0.as_str(), c.first.1.as_str()) {
                &c.second
            } else {
                &c.first
            };
            let selector = format!("scheduled-close-{}-{what}", c.session);
            words = words.child(
                div()
                    .id(SharedString::from(format!("week-close-{i}")))
                    .debug_selector(move || selector)
                    .flex()
                    .items_center()
                    .gap(px(size::HEAD_GAP))
                    .min_h(px(size::ROW))
                    .px(px(size::HEAD_GAP))
                    .mx(px(-size::HEAD_GAP))
                    .rounded(px(size::RADIUS))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.raised))
                    .tooltip(kit::tip(format!("Show {}", to.2)))
                    .child(kit::state_dot(t.needs))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(px(size::HEAD_GAP))
                            .child(div().text_color(t.text).child(c.session.clone()))
                            .child(div().text_color(t.text2).child(what))
                            .child(
                                div()
                                    .text_size(px(size::SMALL))
                                    .text_color(t.dim)
                                    .child(when),
                            ),
                    )
                    .on_click(self.chooser(&to.0, &to.1, cx)),
            );
        }
        pane::section(
            t,
            format!("Into one session within {} minutes", CLOSE.as_mins()),
        )
        .child(words)
    }

    #[allow(clippy::too_many_arguments)]
    fn mark(
        &self,
        t: &Theme,
        week: &Week,
        l: &Lane,
        m: &Mark,
        on: bool,
        id: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colour = match m.kind {
            Kind::Sent => t.done,
            Kind::Failed => t.error,
            Kind::Coming if on => t.accent,
            Kind::Coming | Kind::Paused => t.chart,
        };
        div()
            .id(SharedString::from(id))
            .absolute()
            .left(relative(week.frac(m.at)))
            .ml(px(-WEEK_MARK_W / 2.))
            .top(px((WEEK_LANE - WEEK_MARK_H) / 2.))
            .w(px(WEEK_MARK_W))
            .h(px(WEEK_MARK_H))
            .rounded(px(WEEK_MARK_RADIUS))
            .cursor_pointer()
            .map(|d| {
                if m.kind == Kind::Paused {
                    d.border_1().border_color(t.dim)
                } else {
                    d.bg(colour)
                }
            })
            .tooltip(kit::tip(m.tip.clone()))
            .on_click(self.chooser(&l.node, &l.id, cx))
            .into_any_element()
    }

    /// A lane's ground: the day behind shaded, the days ruled, now a line.
    fn ground(&self, t: &Theme, week: &Week) -> Div {
        let now = week.frac(week.now);
        let mut d = div().relative().flex_1().h(px(WEEK_LANE)).child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(relative(now))
                .bg(t.raised),
        );
        for m in week.midnights() {
            d = d.child(
                div()
                    .absolute()
                    .left(relative(week.frac(m.timestamp())))
                    .top_0()
                    .h_full()
                    .w(px(1.))
                    .bg(t.divider),
            );
        }
        d.child(
            div()
                .absolute()
                .left(relative(now))
                .top_0()
                .h_full()
                .w(px(WEEK_NOW_W))
                .bg(t.text2),
        )
    }

    /// The days' names over the lanes, and now.
    fn axis(&self, t: &Theme, week: &Week) -> Div {
        let zone = TimeZone::system();
        let now = week.now.to_zoned(zone.clone());
        let today = now.date();
        let at = week.frac(week.now);
        let now_words = format!("now {}", now.strftime("%H:%M"));
        let names: Vec<_> = week
            .midnights()
            .into_iter()
            .map(|m| {
                let name = match (m.date() - today).get_days() {
                    0 => "Today".to_string(),
                    1 => "Tomorrow".to_string(),
                    _ => m.strftime("%a %-d").to_string(),
                };
                (week.frac(m.timestamp()), name)
            })
            .collect();
        let placed = self.axis.borrow().as_ref().map(|r| place(at, &names, r));
        let crowded = placed.as_ref().is_some_and(|p| p.crowded);
        let now_name = div()
            .absolute()
            .top(px(WEEK_AXIS_TOP))
            .px(px(WEEK_AXIS_PAD))
            .whitespace_nowrap()
            .text_color(t.text)
            .font_weight(FontWeight::SEMIBOLD)
            .child(now_words.clone());
        let mut d = div()
            .relative()
            .flex_1()
            .h(px(WEEK_LANE))
            .text_size(px(size::SMALL))
            .text_color(t.text2)
            .child(measure(self.axis.clone(), now_words, &names));
        // Until the axis is measured, its words wait a draw.
        let Some(placed) = placed else {
            return d;
        };
        d = d.child(if crowded {
            now_name.right(relative(1. - at))
        } else {
            now_name.left(relative(at))
        });
        for (i, (f, name)) in names.into_iter().enumerate() {
            if placed.covered.contains(&i) {
                continue;
            }
            d = d.child(
                div()
                    .absolute()
                    .left(relative(f))
                    .top(px(WEEK_AXIS_TOP))
                    .pl(px(WEEK_AXIS_PAD))
                    .whitespace_nowrap()
                    .child(name),
            );
        }
        d
    }
}

/// The week's axis as last laid out: its width and its words' widths, in
/// pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisRoom {
    pub width: f32,
    /// Now's name with its padding on both sides.
    pub now: f32,
    /// Each day's name with its padding, in the axis' order.
    pub days: Vec<f32>,
}

pub type Measured = std::rc::Rc<std::cell::RefCell<Option<AxisRoom>>>;

/// Where now's name goes and which days' names are left out.
#[derive(Debug, PartialEq)]
pub struct Placed {
    /// Now's name stands before its line, not after it.
    pub crowded: bool,
    pub covered: Vec<usize>,
}

/// Now's name stands after its line, or before it where the next day's
/// name would be under it. A day's name that would run into now's,
/// whichever side of its line now's stands, or into the day's name before
/// it, is left out.
pub fn place(at: f32, names: &[(f32, String)], room: &AxisRoom) -> Placed {
    let pixels = |share: f32| share * room.width;
    let crowded = names
        .iter()
        .any(|(f, _)| *f > at && pixels(f - at) < room.now);
    let now_at = pixels(at);
    let (now_from, now_to) = if crowded {
        (now_at - room.now, now_at)
    } else {
        (now_at, now_at + room.now)
    };
    let mut covered = Vec::new();
    let mut shown_to = f32::NEG_INFINITY;
    for (i, (f, _)) in names.iter().enumerate() {
        let from = pixels(*f);
        let to = from + room.days.get(i).copied().unwrap_or(0.);
        if (from < now_to && to > now_from) || from < shown_to {
            covered.push(i);
        } else {
            shown_to = to;
        }
    }
    Placed { crowded, covered }
}

/// Records the axis' width and its words' widths, as the axis draws them,
/// and draws again when they changed.
fn measure(room: Measured, now_words: String, names: &[(f32, String)]) -> impl IntoElement {
    let names: Vec<String> = names.iter().map(|(_, n)| n.clone()).collect();
    gpui::canvas(
        move |bounds, window, cx| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let width = |words: &str, weight: FontWeight| {
                let mut font = style.font();
                font.weight = weight;
                let run = gpui::TextRun {
                    len: words.len(),
                    font,
                    color: style.color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(words.to_string().into(), size, &[run], None);
                f32::from(line.width)
            };
            let measured = AxisRoom {
                width: f32::from(bounds.size.width),
                now: width(&now_words, FontWeight::SEMIBOLD) + 2. * WEEK_AXIS_PAD,
                days: names
                    .iter()
                    .map(|n| width(n, style.font_weight) + WEEK_AXIS_PAD)
                    .collect(),
            };
            if room.borrow().as_ref() != Some(&measured) {
                *room.borrow_mut() = Some(measured);
                // A refresh asked for while drawing is dropped, so ask after it.
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

fn lane(label: impl IntoElement, track: Div, on: bool, t: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(WEEK_LANE))
        .rounded(px(size::RADIUS))
        .when(on, |d| d.bg(t.accent_soft()))
        .child(
            div()
                .flex_none()
                .w(px(WEEK_LABEL_W))
                .pl(px(WEEK_AXIS_PAD))
                .pr(px(size::HEAD_GAP))
                .child(label),
        )
        .child(track)
}

fn legend(t: &Theme, paused: bool) -> Div {
    let item = |c: Hsla, hollow: bool, w: &'static str| {
        div()
            .flex()
            .flex_none()
            .whitespace_nowrap()
            .items_center()
            .gap(px(WEEK_AXIS_PAD))
            .child(
                div()
                    .w(px(WEEK_MARK_W))
                    .h(px(WEEK_MARK_H))
                    .rounded(px(WEEK_MARK_RADIUS))
                    .map(|d| {
                        if hollow {
                            d.border_1().border_color(c)
                        } else {
                            d.bg(c)
                        }
                    }),
            )
            .child(w)
    };
    // Where the week is narrow its words go on below, never cut off.
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(size::PAD))
        .gap_y(px(size::HEAD_GAP))
        .pt(px(size::HEAD_GAP))
        .pl(px(WEEK_LABEL_W))
        .text_size(px(size::SMALL))
        .text_color(t.dim)
        .child(item(t.done, false, "sent"))
        .child(item(t.error, false, "failed"))
        .child(item(t.chart, false, "will send"))
        .when(paused, |d| d.child(item(t.dim, true, "paused")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_scheduled_contract::{Schedule, Target};

    fn prompt(id: &str, cron: &str, sessions: &[&str]) -> ScheduledPrompt {
        let mut t: ScheduledPrompt = serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "prompt": "p",
            "targets": [],
            "schedule": {"type": "cron", "expression": cron, "timezone": "UTC"},
            "enabled": true,
            "paused": false,
            "created_at": "2026-06-01T00:00:00Z",
            "updated_at": "2026-06-01T00:00:00Z",
        }))
        .unwrap();
        t.targets = sessions
            .iter()
            .map(|s| Target {
                session_name: s.to_string(),
                unix_user: String::new(),
            })
            .collect();
        t
    }

    #[test]
    fn two_prompts_into_one_session_close_together_are_one_line_with_their_count() {
        let now: Timestamp = "2026-06-29T00:00:00Z".parse().unwrap(); // a Monday
        let triage = prompt("triage", "45 8 * * 1-5", &["lead"]);
        let standup = prompt("standup", "0 9 * * 1-5", &["lead", "ops"]);
        let apart = prompt("apart", "0 12 * * *", &["lead"]);
        let elsewhere = prompt("elsewhere", "0 9 * * *", &["other"]);
        let prompts: Vec<(&str, &ScheduledPrompt)> = [&triage, &standup, &apart, &elsewhere]
            .into_iter()
            .map(|t| ("n", t))
            .collect();
        let w = week(&prompts, now);
        assert_eq!(w.close.len(), 1, "{:?}", w.close);
        let c = &w.close[0];
        assert_eq!(c.session, "lead");
        assert_eq!(
            (c.first.2.as_str(), c.second.2.as_str()),
            ("triage", "standup")
        );
        assert_eq!(c.apart, Some(15));
        assert_eq!(c.count, 5);
        assert_eq!(c.next, "2026-06-29T08:45:00Z".parse::<Timestamp>().unwrap());
        // Each weekday's send is a mark; a paused prompt's would-be sends are
        // drawn apart and come close to nothing.
        assert_eq!(w.lanes[0].marks.len(), 5);
        let mut quiet = standup.clone();
        quiet.paused = true;
        let prompts: Vec<(&str, &ScheduledPrompt)> = vec![("n", &triage), ("n", &quiet)];
        let w = week(&prompts, now);
        assert!(w.close.is_empty());
        assert!(w.lanes[1].marks.iter().all(|m| m.kind == Kind::Paused));
        assert_eq!(w.lanes[1].status, Some("paused"));
    }

    #[test]
    fn a_prompt_too_frequent_to_mark_is_a_steady_band_and_still_comes_close() {
        let now: Timestamp = "2026-06-29T00:00:00Z".parse().unwrap();
        let mut watch = prompt("watch", "", &["ops"]);
        watch.schedule = Schedule {
            kind: "interval".into(),
            every_minutes: 5,
            ..watch.schedule.clone()
        };
        let daily = prompt("daily", "2 10 * * *", &["ops"]);
        let prompts: Vec<(&str, &ScheduledPrompt)> = vec![("n", &watch), ("n", &daily)];
        let w = week(&prompts, now);
        assert!(w.lanes[0].steady.is_some());
        assert!(w.lanes[0].marks.is_empty());
        let c = &w.close[0];
        assert_eq!(c.count, 7, "every send of the daily prompt");
        assert_eq!(c.apart, None, "how far apart differs");
    }

    /// The axis at 21:06 of the second of eight days: Today, Tomorrow, Thu 3.
    fn evening() -> (f32, Vec<(f32, String)>) {
        let day = 1. / 8.;
        let at = (1. + 21.1 / 24.) * day;
        let names = ["Today", "Tomorrow", "Thu 3"]
            .iter()
            .enumerate()
            .map(|(i, n)| ((i + 1) as f32 * day, n.to_string()))
            .collect();
        (at, names)
    }

    fn room(width: f32) -> AxisRoom {
        AxisRoom {
            width,
            now: 75.,
            days: vec![40., 62., 44.],
        }
    }

    #[test]
    fn now_before_its_line_leaves_out_a_today_it_would_run_into() {
        // ahjo-7md: at 1600 px the axis is about 670 px wide, and Today
        // ended under now's name.
        let (at, names) = evening();
        let placed = place(at, &names, &room(670.));
        assert_eq!(
            placed,
            Placed {
                crowded: true,
                covered: vec![0]
            }
        );
    }

    #[test]
    fn a_wide_axis_keeps_today_beside_now() {
        let (at, names) = evening();
        let placed = place(at, &names, &room(3000.));
        assert_eq!(
            placed,
            Placed {
                crowded: true,
                covered: vec![]
            }
        );
    }

    #[test]
    fn in_the_morning_now_stands_after_its_line_and_today_is_left_out_only_when_it_would_reach_it()
    {
        let day = 1. / 8.;
        let (_, names) = evening();
        let at = (1. + 8. / 24.) * day;
        let placed = place(at, &names, &room(1000.));
        assert_eq!(
            placed,
            Placed {
                crowded: false,
                covered: vec![]
            }
        );
        let early = (1. + 1. / 24.) * day;
        assert_eq!(place(early, &names, &room(1000.)).covered, vec![0]);
    }

    #[test]
    fn a_narrow_axis_leaves_out_the_days_names_that_would_run_into_the_one_before() {
        let (at, names) = evening();
        let placed = place(at, &names, &room(150.));
        assert_eq!(
            placed,
            Placed {
                crowded: true,
                covered: vec![0, 2]
            }
        );
    }
}

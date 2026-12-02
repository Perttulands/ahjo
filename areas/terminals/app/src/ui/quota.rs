//! The quota at the foot of the Sessions rail: each harness's weekly
//! quota left, the five hours instead while they are spent, read from the
//! serving node when the app first reaches it and again when the pointer
//! rests on it and the reading is older than [`STALE`]. Nothing runs on a
//! timer. Its tip says each window, agy's accounts and the reading's age.

use super::page::Terminals;
use crate::theme::{Theme, size};
use ahjo_app_kit::clock;
use ahjo_core::NodeId;
use ahjo_harness_contract::quota::{Quota, Quotas, ShowQuota, Window};
use gpui::{
    AnyElement, Context, InteractiveElement, ParentElement, Styled, div, prelude::*, px, relative,
};
use std::time::{Duration, Instant, SystemTime};

/// A reading older than this is read again when the pointer rests on it.
pub const STALE: Duration = Duration::from_secs(15 * 60);
/// Under this percent left, the quota draws in the colour of what needs
/// the user.
const LOW: f64 = 10.0;

#[derive(Default)]
pub struct QuotaState {
    /// The last answer, and when it came.
    read: Option<(Result<Quotas, String>, Instant)>,
    reading: bool,
}

impl QuotaState {
    fn stale(&self) -> bool {
        !self.reading
            && self
                .read
                .as_ref()
                .is_none_or(|(_, at)| at.elapsed() >= STALE)
    }
}

impl Terminals {
    /// Reads the quota from the serving node unless a reading is fresh or
    /// on its way.
    pub(super) fn read_quota(&mut self, cx: &mut Context<Self>) {
        if !self.quota.stale() {
            return;
        }
        let Some(node) = self.host.nodes(cx).first().map(|n| n.id.0.clone()) else {
            return;
        };
        self.quota.reading = true;
        let task = self.host.call(NodeId(node), ShowQuota {}, cx);
        cx.spawn(async move |page, cx| {
            let answer = task.await;
            let _ = page.update(cx, |page, cx| {
                let answer = answer.map_err(|e| e.message);
                if let Err(e) = &answer {
                    log::warn!("the quota did not read: {e}");
                }
                page.quota.read = Some((answer, Instant::now()));
                page.quota.reading = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// The rail's foot: a line per harness, or nothing before the first
    /// reading and when the node reads no harness.
    pub(super) fn quota_foot(&self, t: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (read, _) = self.quota.read.as_ref()?;
        let now = unix_now();
        let rows: Vec<AnyElement> = match read {
            Ok(q) if q.harnesses.is_empty() => return None,
            Ok(q) => q.harnesses.iter().map(|h| row(t, h, now)).collect(),
            Err(e) => vec![
                div()
                    .text_size(px(size::NOTE))
                    .text_color(t.dim)
                    .child(format!("Quota not read: {e}"))
                    .into_any_element(),
            ],
        };
        let tip = self.quota_tip(now);
        Some(
            div()
                .id("rail-quota")
                .debug_selector(|| "rail-quota".into())
                .flex_none()
                .border_t_1()
                .border_color(t.divider)
                .px(px(size::ROW_PAD))
                .py(px(6.))
                .children(rows)
                .on_hover(cx.listener(|page, hovered: &bool, _, cx| {
                    if *hovered {
                        page.read_quota(cx);
                    }
                }))
                .tooltip(ahjo_app_kit::widgets::kit::tip(tip))
                .into_any_element(),
        )
    }

    /// Every window with its reset, agy's accounts one by one, and how old
    /// the reading is, in the app's mono face so the columns line up.
    fn quota_tip(&self, now: i64) -> String {
        let Some((read, _)) = &self.quota.read else {
            return String::new();
        };
        let mut lines = vec![];
        match read {
            Err(e) => lines.push(format!("The quota did not read: {e}")),
            Ok(q) => {
                for (n, h) in q.harnesses.iter().enumerate() {
                    if n > 0 {
                        lines.push(String::new());
                    }
                    tip_lines(&mut lines, h, now);
                }
            }
        }
        if self.quota.reading {
            lines.push(String::new());
            lines.push("Reading again…".into());
        }
        lines.join("\n")
    }
}

fn tip_lines(lines: &mut Vec<String>, h: &Quota, now: i64) {
    let ms = minute_ms;
    let window = |label: &str, w: &Window| match w.resets_at {
        Some(at) => format!(
            "{label:<10}{:>4} left, full {}",
            percent(w.left),
            clock::ahead(ms(at), ms(now))
        ),
        None => format!("{label:<10}{:>4} left", percent(w.left)),
    };
    let age = h
        .read_at
        .map(|at| format!(", read {}", clock::ago(now.saturating_sub(at))))
        .unwrap_or_default();
    lines.push(format!("{}{age}", h.harness));
    if let Some(e) = &h.error {
        lines.push(e.clone());
        return;
    }
    if let Some(w) = &h.week {
        lines.push(window(
            if h.accounts.is_empty() {
                "week"
            } else {
                "week, all"
            },
            w,
        ));
    }
    if let Some(w) = &h.five_hours {
        lines.push(window("5 hours", w));
    }
    for a in &h.accounts {
        // An account kept for one use says so instead of its reset: it is
        // not counted, and the line stays within the tip.
        lines.push(match (&a.week, &a.error, &a.kept_for) {
            (Some(w), _, Some(use_)) => {
                format!("{:<10}{:>4} left, kept for {use_}", a.name, percent(w.left))
            }
            (Some(w), _, None) => window(&a.name, w),
            (None, Some(e), _) => format!("{:<10}{e}", a.name),
            (None, None, _) => format!("{:<10}not read", a.name),
        });
    }
}

/// A harness's line: its name, a bar and the percent left of the window
/// that binds, and the weekday it fills again; while the five hours are
/// spent, when they come back.
fn row(t: &Theme, h: &Quota, now: i64) -> AnyElement {
    let name = div()
        .w(px(size::QUOTA_NAME))
        .flex_none()
        .text_color(t.text)
        .child(h.harness.clone());
    let line = div()
        .h(px(size::QUOTA_ROW))
        .flex()
        .items_center()
        .text_size(px(size::NOTE))
        .child(name);
    let ms = minute_ms;
    let Some((w, five)) = h.binding().filter(|_| h.error.is_none()) else {
        return line
            .child(div().text_color(t.dim).child("not read"))
            .into_any_element();
    };
    if five {
        let back = w
            .resets_at
            .map(|at| format!("5h spent · back {}", clock::hhmm(ms(at))))
            .unwrap_or_else(|| "5h spent".into());
        return line
            .child(div().flex_1().text_right().text_color(t.needs).child(back))
            .into_any_element();
    }
    let low = w.left < LOW;
    let ink = if low { t.needs } else { t.chart };
    line.child(
        div()
            .w(px(size::QUOTA_BAR_W))
            .h(px(size::QUOTA_BAR_H))
            .flex_none()
            .rounded(px(size::QUOTA_BAR_H))
            .bg(t.raised)
            .child(
                div()
                    .h_full()
                    .rounded(px(size::QUOTA_BAR_H))
                    .w(relative((w.left / 100.).clamp(0.02, 1.) as f32))
                    .bg(ink),
            ),
    )
    .child(
        div()
            .flex_1()
            .text_right()
            .text_color(if low { t.needs } else { t.text })
            .child(percent(w.left)),
    )
    .child(
        div()
            .w(px(size::QUOTA_DAY))
            .flex_none()
            .text_right()
            .text_size(px(size::SMALL))
            .text_color(t.dim)
            .child(
                w.resets_at
                    .map(|at| clock::day(ms(at), ms(now)))
                    .unwrap_or_default(),
            ),
    )
    .into_any_element()
}

/// A moment in Unix seconds as Unix ms at its nearest minute: a window
/// filling at 16:59:59 says 17:00.
fn minute_ms(secs: i64) -> u64 {
    ((secs.max(0) as u64 + 30) / 60) * 60 * 1000
}

fn percent(left: f64) -> String {
    format!("{}%", left.round() as i64)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_harness_contract::quota::Account;

    #[test]
    fn a_reading_is_read_again_only_once_stale_and_not_while_one_is_on_its_way() {
        let mut state = QuotaState::default();
        assert!(state.stale(), "never read");
        state.read = Some((Ok(Quotas::default()), Instant::now()));
        assert!(!state.stale(), "just read");
        state.read = Some((Ok(Quotas::default()), Instant::now() - STALE));
        assert!(state.stale());
        state.reading = true;
        assert!(!state.stale(), "a reading on its way");
    }

    #[test]
    fn the_tip_says_an_error_and_an_account_kept_for_another_use() {
        let week = Some(Window {
            left: 50.,
            resets_at: None,
        });
        let mut lines = vec![];
        tip_lines(
            &mut lines,
            &Quota {
                harness: "agy".into(),
                week,
                accounts: vec![
                    Account {
                        name: "tavern".into(),
                        week,
                        kept_for: Some("tavern".into()),
                        error: None,
                    },
                    Account {
                        name: "two".into(),
                        error: Some("timed out".into()),
                        ..Account::default()
                    },
                ],
                ..Quota::default()
            },
            0,
        );
        assert_eq!(
            lines,
            [
                "agy",
                "week, all  50% left",
                "tavern     50% left, kept for tavern",
                "two       timed out",
            ]
        );
    }
}

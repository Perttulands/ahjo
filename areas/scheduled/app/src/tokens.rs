//! The page's measures. Colours, sizes and fades come from the app kit's
//! theme; these are the few this page adds.

/// A button that waits for the node's answer.
pub const BUSY: f32 = 0.5;
/// The editor: its width beside the slot, and its fields'.
pub const EDITOR_W: f32 = 460.;
pub const SHORT_FIELD: f32 = 90.;
pub const DATE_FIELD: f32 = 130.;
pub const CRON_FIELD: f32 = 260.;
pub const DAY_W: f32 = 42.;
/// Between the choices in a row of them: sessions, modes, days, zones.
pub const TOGGLE_GAP: f32 = 6.;
/// The head's search; the room the week's dates keep before the kinds
/// and the looks fold into the head's menu.
pub const SEARCH_W: f32 = 160.;
pub const RANGE_LEAST: f32 = 120.;
/// A time in a history: when it was.
pub const SEND_WHEN_W: f32 = 130.;
/// A kind's mark: a prompt's round, a timer's square, a run's bar.
pub const MARK: f32 = 8.;
pub const RUN_MARK_W: f32 = 14.;
pub const RUN_MARK_H: f32 = 5.;
/// An occurrence on the week: how much of its state's colour fills one
/// that happened, and how much edges one coming.
pub const PAST_FILL: f32 = 0.2;
pub const COMING_EDGE: f32 = 0.7;
/// Something instant (a send) is drawn as long as this, in minutes.
pub const LEAST_MINUTES: i64 = 30;
/// Below this height an occurrence shows only its name, not its time.
pub const TWO_LINES: f32 = 34.;
/// The agenda: a time's column.
pub const AGENDA_TIME_W: f32 = 110.;

//! The Operations page: what runs on its own, when, and how it went. One
//! week as a calendar (or an agenda) of every node's scheduled prompts
//! and the host's systemd timers, each kind told by its mark's shape and
//! each time's state by its colour. A press on an empty time opens the
//! editor beside it for a new prompt; a press on a time
//! shows its operation in the inspector in the panel: what it is for, who
//! does it, when, how it stands and what happened each time, and for a
//! prompt Edit, Send now, Pause or Resume, Duplicate and Delete. Timers
//! are shown, not changed: the host owns them. Relay runs are not here:
//! a relay is started on purpose, and its runs show on the Relays page.
//!
//! Prompts are read when shown and after a node's change event; timers
//! as the page opens, as the week moves and on Refresh (they send no
//! event). Now moves every 30 s while the page is shown, and nothing
//! ticks while it is not.
//!
//! The sessions to send to come from the Sessions page's published read model.

mod editor;
mod form;
mod inspector;
pub mod ops;
mod page;
mod state;
mod tokens;
mod view;

use ahjo_app_kit::{Mounted, mount};
use gpui::App;

pub use page::ScheduledPage;

/// The page's id in view control and settings, and the node area it needs.
pub const NAME: &str = "scheduled";

/// Makes the page; the app lists this in its `PAGES`.
pub fn build(host: ahjo_app_kit::Host, window: &mut gpui::Window, cx: &mut App) -> Mounted {
    mount(host, window, cx, ScheduledPage::new)
}

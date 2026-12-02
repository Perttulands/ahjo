//! The scheduled area: scheduled prompts, each pasted into named sessions on
//! a schedule (#189), CHROTE's scheduler ported (`docs/scheduled-tasks.md`
//! in CHROTE). It serves the `scheduled_*` commands
//! ([`ahjo_scheduled_contract::commands`]), which the app calls too, and
//! delivers through the node's
//! [`ahjo_term::Sessions`], so a node needs an area providing them.
//!
//! What differs from CHROTE: it re-reads every prompt every 30 seconds. Here
//! the node keeps when each prompt is next due, and its one timer sleeps until
//! the earliest of them; with nothing scheduled there is no timer at all.
//! Their files are read when a command asks and when a prompt falls due.
//! A prompt's targets are this node's sessions.
//!
//! A send is never repeated: it is written ahead into the prompt's file before
//! anything is sent, and nothing is sent if that write fails. A prompt whose
//! file will not read, whose send could not be written ahead or recorded, or
//! which the node finds still mid-send as it starts, is held back (`held` in
//! the commands' answers, an event in the node's log) until it is edited or resumed. A due
//! prompt another call holds waits for that claim to be given back, which
//! wakes the timer.
//!
//! Its config section, `[scheduled]`:
//!
//! ```toml
//! [scheduled]
//! dir = "scheduled-prompts"   # the prompts' folder; this name in the config folder if absent
//! ```

mod commands;
mod runner;
mod service;
mod store;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahjo_core::TypedCommand;
use ahjo_node_kit::{Area, BoxFuture, Built, Channel, Client, Command, Listing, Setup};
use ahjo_term::Sessions;
use anyhow::{Context, Result};
use serde::Deserialize;
use tokio::task::JoinHandle;

use commands::Ctx;
use runner::SessionsRunner;
pub use service::{Create, Error, Invalid, Patch, Runner, Scheduled};

/// The area's name and config section.
pub const NAME: &str = "scheduled";

/// How `bin/ahjo` lists the area.
pub const LISTING: Listing = Listing {
    name: NAME,
    kinds: ahjo_scheduled_contract::KINDS,
    commands: &[
        ahjo_scheduled_contract::commands::ScheduledList::NAME,
        ahjo_scheduled_contract::commands::ScheduledShow::NAME,
        ahjo_scheduled_contract::commands::ScheduledCreate::NAME,
        ahjo_scheduled_contract::commands::ScheduledEdit::NAME,
        ahjo_scheduled_contract::commands::ScheduledCopy::NAME,
        ahjo_scheduled_contract::commands::ScheduledPause::NAME,
        ahjo_scheduled_contract::commands::ScheduledResume::NAME,
        ahjo_scheduled_contract::commands::ScheduledSend::NAME,
        ahjo_scheduled_contract::commands::ScheduledDelete::NAME,
    ],
    build: &build,
};

/// How long the timer waits for the sessions to be listed before firing
/// what fell due while the node was down.
const SESSIONS_LISTED_WITHIN: Duration = Duration::from_secs(3);

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Section {
    /// The prompts' folder. Set it only where this node's scheduler should
    /// fire them.
    dir: Option<PathBuf>,
}

struct ScheduledArea {
    ctx: Arc<Ctx>,
    /// The timer and the rename followers, stopped with the node.
    running: Mutex<Vec<JoinHandle<()>>>,
}

/// Builds the area from `[scheduled]`; once every area is built, reads the
/// prompts, follows session renames and starts the timer.
pub fn build(setup: &Setup) -> Result<Built> {
    let section: Section = setup.config.section(NAME)?;
    let dir = match &section.dir {
        Some(dir) => setup.config.path(dir),
        None => {
            store::move_old_folder(&setup.dir)?;
            setup.dir.join(store::FOLDER)
        }
    };
    let (node, events) = (setup.node.id.clone(), setup.events.clone());
    Built::then(move |provided| {
        let sessions = provided
            .get::<dyn Sessions>()
            .context("scheduled delivers into sessions")?;
        let scheduled = Arc::new(
            Scheduled::new(dir, Arc::new(SessionsRunner::new(sessions.clone())))
                .with_events(events),
        );
        scheduled.prime()?;
        // A renamed session keeps its prompts.
        let mut running = scheduled.follow_renames(sessions.as_ref());
        // Prompts that fell due while the node was down fire once tmux's
        // sessions are listed, not into an empty list.
        running.push(tokio::spawn({
            let (scheduled, mut listed) = (scheduled.clone(), sessions.watch());
            async move {
                let first = listed.changed();
                let _ = tokio::time::timeout(SESSIONS_LISTED_WITHIN, first).await;
                scheduled.run().await
            }
        }));
        Ok(Arc::new(ScheduledArea {
            ctx: Arc::new(Ctx { node, scheduled }),
            running: Mutex::new(running),
        }) as Arc<dyn Area>)
    })
}

impl Area for ScheduledArea {
    fn commands(&self) -> Vec<Command> {
        commands::commands(&self.ctx)
    }

    fn channel(&self, _: Client) -> Option<Box<dyn Channel>> {
        Some(Box::new(Changes {
            scheduled: self.ctx.scheduled.clone(),
            watching: None,
        }))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            for handle in self.running.lock().unwrap().drain(..) {
                handle.abort();
            }
        })
    }
}

struct Changes {
    scheduled: Arc<Scheduled>,
    watching: Option<tokio::sync::watch::Receiver<u64>>,
}

impl Channel for Changes {
    fn receive(&mut self, frame: Vec<u8>) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            match frame.as_slice() {
                [ahjo_scheduled_contract::WATCH, 1] => {
                    let mut watching = self.scheduled.updates();
                    watching.mark_changed();
                    self.watching = Some(watching);
                }
                [ahjo_scheduled_contract::WATCH, 0] => self.watching = None,
                _ => {}
            }
        })
    }

    fn next(&mut self) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            match &mut self.watching {
                Some(watching) => {
                    watching.changed().await.ok()?;
                    Some(vec![ahjo_scheduled_contract::CHANGED])
                }
                None => std::future::pending().await,
            }
        })
    }
}

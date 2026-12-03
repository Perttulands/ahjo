//! The overview: `overview_show`, one read of what needs attention across
//! the node's sessions, relay runs, scheduled prompts and issues. It keeps
//! nothing. Each answer is worked out when it is asked from the owning
//! areas' own list commands, run through the node's one API
//! ([`ahjo_node_kit::Commands`]) at once, each given [`WAIT`]; a part whose
//! area is off, fails or does not answer in time is named under
//! `unavailable`, never left out unsaid.
//!
//! It has no config of its own beyond `[overview] enabled`, and no page.

mod shape;

use std::time::Duration;

use ahjo_core::{Error, TypedCommand};
use ahjo_issue_contract::commands::{IssuesListed, ListIssues};
use ahjo_node_kit::{Area, Built, Command, Commands, Effect, Listing, Setup};
use ahjo_overview_contract::{OverviewShow, OverviewShown, Unavailable};

pub use shape::{Read, shape};

pub const LISTING: Listing = Listing {
    name: "overview",
    kinds: &[],
    commands: ahjo_overview_contract::NAMES,
    build: &build,
};

/// How long each owning area has to answer.
pub const WAIT: Duration = Duration::from_secs(5);

/// The name the call log gives the overview's calls.
const CALLER: &str = "overview";

pub fn build(setup: &Setup) -> anyhow::Result<Built> {
    Built::now(Overview {
        commands: setup.commands.clone(),
        node: setup.node.id.to_string(),
    })
}

struct Overview {
    commands: Commands,
    node: String,
}

impl Area for Overview {
    fn commands(&self) -> Vec<Command> {
        let commands = self.commands.clone();
        let node = self.node.clone();
        vec![Command::for_request::<OverviewShow, _, _>(
            Effect::Reads,
            move |request| show(commands.clone(), node.clone(), request),
        )]
    }
}

async fn show(
    commands: Commands,
    node: String,
    request: OverviewShow,
) -> Result<OverviewShown, Error> {
    let since = match request.since.as_deref() {
        None => None,
        Some(since) => Some(since.parse::<jiff::Timestamp>().map_err(|error| {
            Error::new(
                "invalid_argument",
                format!("since is not an RFC 3339 time ({since}): {error}"),
            )
        })?),
    };
    let now = jiff::Timestamp::now();
    let mut unavailable = Vec::new();
    let (sessions, runs, scheduled, issues) = tokio::join!(
        ask(&commands, ahjo_terminals_contract::commands::SessionList {}),
        ask(
            &commands,
            ahjo_relays_contract::run_commands::RunList { relay: None }
        ),
        ask(
            &commands,
            ahjo_scheduled_contract::commands::ScheduledList { full: Some(true) }
        ),
        every_open_issue(&commands),
    );
    let read = Read {
        sessions: kept("sessions", sessions, &mut unavailable),
        runs: kept("runs", runs, &mut unavailable),
        scheduled: kept("scheduled", scheduled, &mut unavailable),
        issues: kept("issues", issues, &mut unavailable),
    };
    let mut shown = shape(read, now, since);
    shown.node = node;
    shown.unavailable = unavailable;
    Ok(shown)
}

/// Runs `C`, given [`WAIT`] to answer.
async fn ask<C: TypedCommand>(
    commands: &Commands,
    request: C,
) -> (&'static str, Result<C::Output, Error>) {
    let answer = tokio::time::timeout(WAIT, commands.call(CALLER, &request))
        .await
        .unwrap_or_else(|_| {
            Err(Error::new(
                "timeout",
                format!("{} did not answer in {} s", C::NAME, WAIT.as_secs()),
            ))
        });
    (C::NAME, answer)
}

/// Every open issue: issue_list answers a page at a time, so this follows
/// its cursor to the end, all of it given [`WAIT`].
async fn every_open_issue(commands: &Commands) -> (&'static str, Result<IssuesListed, Error>) {
    let every = async {
        let mut request = ListIssues {
            limit: Some(500),
            ..ListIssues::default()
        };
        let mut every: Option<IssuesListed> = None;
        loop {
            let page = commands.call(CALLER, &request).await?;
            request.cursor = page.next_cursor.clone();
            match &mut every {
                None => every = Some(page),
                // Each page names every project, in the same order.
                Some(every) => {
                    for (kept, more) in every.projects.iter_mut().zip(page.projects) {
                        kept.items.extend(more.items);
                    }
                }
            }
            if request.cursor.is_none() {
                break;
            }
        }
        Ok(every.expect("one page at least"))
    };
    let answer = tokio::time::timeout(WAIT, every).await.unwrap_or_else(|_| {
        Err(Error::new(
            "timeout",
            format!(
                "{} did not answer in {} s",
                ListIssues::NAME,
                WAIT.as_secs()
            ),
        ))
    });
    (ListIssues::NAME, answer)
}

/// The answer, or none with the part named as unavailable.
fn kept<T>(
    part: &str,
    (command, answer): (&'static str, Result<T, Error>),
    unavailable: &mut Vec<Unavailable>,
) -> Option<T> {
    match answer {
        Ok(answer) => Some(answer),
        Err(error) => {
            unavailable.push(Unavailable {
                part: part.into(),
                command: command.into(),
                code: error.code.to_string(),
                message: error.message.to_string(),
            });
            None
        }
    }
}

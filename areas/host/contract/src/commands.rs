//! Host and service commands shared by the node and the Host page.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::{Event, Facts, HostTimer, Outcome, Reading, Service};

/// Read this node's host facts and current reading.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostShow {
    /// Include the heaviest processes and recent events.
    pub full: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct HostShown {
    pub facts: Facts,
    pub latest: Reading,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<Event>>,
    pub node: String,
}

/// List this node's services and their state.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceList {}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ServicesListed {
    pub node: String,
    pub services: Vec<Service>,
}

/// Show one service and the state of its units.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceShow {
    /// The service id.
    pub id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ServiceShown {
    pub node: String,
    pub service: Service,
}

/// Start every unit of a service.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceStart {
    /// The service id.
    pub id: String,
}

/// Stop every unit of a service.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceStop {
    /// The service id.
    pub id: String,
}

/// Stop every unit of a service, then start them.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceRestart {
    /// The service id.
    pub id: String,
}

const ACTION_WAIT: Duration = Duration::from_secs(50);

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ServiceActed {
    pub node: String,
    pub service: Service,
    pub errors: Vec<String>,
    pub outcome: Outcome,
}

/// Read the last lines a service's units logged, oldest first.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceRead {
    /// The service id.
    pub id: String,
    /// How many lines to read. Defaults to 40 and is capped at 200 per unit.
    pub lines: Option<usize>,
}

/// List the host's own systemd timers (not the distribution's) with their
/// activations whose start is in a window, day by day: past ones from the
/// journal, with how they ended, and coming ones from systemd's next and
/// calendar. A day with more than 12 is frequent: it gives exact done and
/// failed counts and lists only the running one, the newest 12 failures
/// and the newest past one.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimerList {
    /// The window's start, Unix ms. Defaults to a day ago.
    pub from: Option<u64>,
    /// The window's end, Unix ms, not included. Defaults to a week ahead.
    pub until: Option<u64>,
    /// The IANA zone whose days the activations are grouped in:
    /// `Europe/Helsinki`. Defaults to the node's own.
    pub zone: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct TimersListed {
    pub node: String,
    /// The window read, Unix ms: from `from` up to, not including, `until`.
    pub from: u64,
    pub until: u64,
    pub timers: Vec<HostTimer>,
    /// What could not be read, such as one manager's timers.
    pub errors: Vec<String>,
}

/// The most a timer list waits for systemd: each call has a deadline of
/// its own, and three follow one another.
const TIMER_WAIT: Duration = Duration::from_secs(40);

ahjo_core::typed_commands! {
    names NAMES;
    HostShow => "host_show", HostShown;
    ServiceList => "service_list", ServicesListed;
    ServiceShow => "service_show", ServiceShown;
    ServiceStart => "service_start", ServiceActed, timeout ACTION_WAIT;
    ServiceStop => "service_stop", ServiceActed, timeout ACTION_WAIT;
    ServiceRestart => "service_restart", ServiceActed, timeout ACTION_WAIT;
    ServiceRead => "service_read", ServiceLogged;
    TimerList => "timer_list", TimersListed, timeout TIMER_WAIT;
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ServiceLogged {
    pub node: String,
    #[serde(flatten)]
    pub log: crate::ServiceLog,
}

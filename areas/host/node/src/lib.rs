//! Host readings and service management.
mod commands;
pub mod host;
use ahjo_core::TypedCommand;
use ahjo_host_contract::commands::{
    HostShow, ServiceList, ServiceRead, ServiceRestart, ServiceShow, ServiceStart, ServiceStop,
};
use ahjo_node_kit::{Area, BoxFuture, Built, Channel, Client, Command, Listing, Setup};
use serde::Deserialize;
use std::{path::PathBuf, sync::Arc};
use tokio::{sync::mpsc, task::JoinHandle};

pub const LISTING: Listing = Listing {
    name: "host",
    kinds: &[ahjo_host_contract::HOST..=ahjo_host_contract::HOST_EVENT],
    commands: &[
        HostShow::NAME,
        ServiceList::NAME,
        ServiceShow::NAME,
        ServiceStart::NAME,
        ServiceStop::NAME,
        ServiceRestart::NAME,
        ServiceRead::NAME,
    ],
    build: &build,
};
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Section {
    catalog: Option<PathBuf>,
}
struct HostArea {
    host: Arc<host::Host>,
    services: Arc<host::services::Services>,
    node: String,
    events: Arc<ahjo_node_kit::events::Log>,
}
/// How often the host is read, while someone looks (`every`) and while
/// nobody does (`idle`); a test may want them shorter than a node's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostTimings {
    pub every: std::time::Duration,
    pub idle: std::time::Duration,
}

impl Default for HostTimings {
    fn default() -> HostTimings {
        HostTimings {
            every: host::EVERY,
            idle: host::IDLE,
        }
    }
}

pub fn build(setup: &Setup) -> anyhow::Result<Built> {
    build_timed(setup, HostTimings::default())
}

/// [`build`] with the caller's [`HostTimings`]: a test lists the area with
/// a `build` of its own that calls this.
pub fn build_timed(setup: &Setup, timings: HostTimings) -> anyhow::Result<Built> {
    let section: Section = setup.config.section("host")?;
    let catalog = section
        .catalog
        .as_ref()
        .map(|p| setup.config.path(p))
        .unwrap_or_else(|| setup.dir.join("services.json"));
    Built::now(HostArea {
        host: Arc::new(host::Host::start(
            timings.every,
            timings.idle,
            setup.events.clone(),
        )),
        services: Arc::new(
            host::services::Services::new(catalog).with_events(setup.events.clone()),
        ),
        node: setup.node.id.to_string(),
        events: setup.events.clone(),
    })
}
impl Area for HostArea {
    fn channel(&self, _: Client) -> Option<Box<dyn Channel>> {
        let (tx, rx) = mpsc::channel(32);
        Some(Box::new(Stream {
            host: self.host.clone(),
            tx,
            rx,
            task: None,
        }))
    }
    fn commands(&self) -> Vec<Command> {
        commands::commands(
            self.services.clone(),
            self.events.clone(),
            self.node.clone(),
        )
    }
}
struct Stream {
    host: Arc<host::Host>,
    tx: mpsc::Sender<Vec<u8>>,
    rx: mpsc::Receiver<Vec<u8>>,
    task: Option<JoinHandle<()>>,
}
impl Channel for Stream {
    fn receive(&mut self, frame: Vec<u8>) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Ok(on) = host::decode_on(&frame) {
                if let Some(task) = self.task.take() {
                    task.abort();
                    let _ = task.await;
                }
                while self.rx.try_recv().is_ok() {}
                if on {
                    self.task = Some(tokio::spawn(self.host.stream(self.tx.clone())));
                }
            }
        })
    }
    fn next(&mut self) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(self.rx.recv())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

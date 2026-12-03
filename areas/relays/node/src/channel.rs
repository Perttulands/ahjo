//! Subscription to node-local relay changes; no timer is needed.
use super::Relays;
use ahjo_node_kit::{BoxFuture, Channel};
use ahjo_relays_contract::{
    RUN_CHANGED, RUNS_SNAPSHOT, RunChange, SNAPSHOT, WATCH, WATCH_RUN_CHANGES, WATCH_RUNS,
};
use std::collections::HashMap;
use tokio::sync::broadcast;
pub struct Connection {
    relays: Relays,
    watching: Option<broadcast::Receiver<()>>,
    initial: bool,
    runs: Option<broadcast::Receiver<ahjo_relays_contract::RunProjection>>,
    runs_initial: bool,
    run_versions: HashMap<String, usize>,
    /// Watching for a word of each run's change, and nothing more.
    run_changes: Option<broadcast::Receiver<ahjo_relays_contract::RunProjection>>,
}

impl Connection {
    pub fn new(relays: Relays) -> Self {
        Self {
            relays,
            watching: None,
            initial: false,
            runs: None,
            runs_initial: false,
            run_versions: HashMap::new(),
            run_changes: None,
        }
    }
    pub fn receive(&mut self, frame: &[u8]) -> anyhow::Result<()> {
        match frame {
            [WATCH_RUNS, 0] => {
                self.runs = None;
                self.runs_initial = false;
                self.run_versions.clear();
            }
            [WATCH_RUNS, _] => {
                if self.runs.is_none() {
                    self.runs = Some(self.relays.coordinator.subscribe());
                    self.runs_initial = true;
                }
            }
            [WATCH_RUN_CHANGES, 0] => self.run_changes = None,
            [WATCH_RUN_CHANGES, _] => {
                if self.run_changes.is_none() {
                    self.run_changes = Some(self.relays.coordinator.subscribe());
                }
            }
            [WATCH, 0] => {
                self.watching = None;
                self.initial = false;
            }
            [WATCH, _] => {
                if self.watching.is_none() {
                    self.watching = Some(self.relays.changes.subscribe());
                    self.initial = true;
                }
            }
            _ => anyhow::bail!("watch-relays frame needs one byte"),
        }
        Ok(())
    }
    pub async fn next(&mut self) -> Vec<u8> {
        if self.runs_initial {
            self.runs_initial = false;
            return self.runs_snapshot();
        }
        while !self.initial {
            let relays = async {
                match &mut self.watching {
                    Some(rx) => {
                        let _ = rx.recv().await;
                    }
                    None => std::future::pending().await,
                }
            };
            let runs = async {
                match &mut self.runs {
                    Some(rx) => rx.recv().await.ok(),
                    None => std::future::pending().await,
                }
            };
            let changed = async {
                match &mut self.run_changes {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = relays => break,
                changed = changed => {
                    let word = match changed {
                        Ok(p) => RunChange { run_id: p.run_id, status: p.status, r#final: p.r#final },
                        // Changes came faster than they were sent: say
                        // that some did, not which.
                        Err(broadcast::error::RecvError::Lagged(_)) => RunChange::default(),
                        Err(broadcast::error::RecvError::Closed) => {
                            self.run_changes = None;
                            continue;
                        }
                    };
                    let mut frame = vec![RUN_CHANGED];
                    serde_json::to_writer(&mut frame, &word).expect("a run change serializes");
                    return frame;
                },
                projection = runs => {
                    if let Some(projection) = projection {
                        let version = self.run_versions.entry(projection.run_id.clone()).or_default();
                        if projection.event_count <= *version {
                            continue;
                        }
                        *version = projection.event_count;
                        let mut frame = vec![RUNS_SNAPSHOT];
                        serde_json::to_writer(&mut frame, &vec![projection]).expect("run projection serializes");
                        return frame;
                    }
                    return self.runs_snapshot();
                },
            }
        }
        self.initial = false;
        let mut frame = vec![SNAPSHOT];
        let data = self.relays.store.list_relays().unwrap_or_default();
        serde_json::to_writer(&mut frame, &serde_json::json!({"relays": data}))
            .expect("relay summaries serialize");
        frame
    }
    fn runs_snapshot(&mut self) -> Vec<u8> {
        let mut frame = vec![RUNS_SNAPSHOT];
        let data: Vec<_> = self
            .relays
            .coordinator
            .list(None, false)
            .ok()
            .map(|runs| {
                runs.into_iter()
                    .filter_map(|run| self.relays.coordinator.run(&run.run_id).ok())
                    .collect()
            })
            .unwrap_or_default();
        for projection in &data {
            let version = self
                .run_versions
                .entry(projection.run_id.clone())
                .or_default();
            *version = (*version).max(projection.event_count);
        }
        serde_json::to_writer(&mut frame, &data).expect("run projections serialize");
        frame
    }
}

impl Channel for Connection {
    fn receive(&mut self, frame: Vec<u8>) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let _ = Connection::receive(self, &frame);
        })
    }
    fn next(&mut self) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move { Some(Connection::next(self).await) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahjo_relay_engine::{Coordinator, LabExecutor, RunSettings, Store};
    struct NoResolver;
    impl ahjo_issue_contract::Resolver for NoResolver {
        fn resolve<'a>(&'a self, _: &'a str) -> ahjo_issue_contract::Resolving<'a> {
            Box::pin(async { Err(ahjo_core::Error::new("bad_request", "unused")) })
        }
    }
    #[tokio::test]
    async fn watches_relays_and_unsubscribes() {
        let root = ahjo_testkit::fresh_dir("relays-channel");
        let coordinator =
            Coordinator::open(&root, RunSettings::default(), Box::new(LabExecutor)).unwrap();
        let relays = Relays {
            store: Store::new(&root),
            coordinator,
            notify_task: None,
            changes: broadcast::channel(32).0,
            resolver: std::sync::Arc::new(NoResolver),
            node: "test".into(),
        };
        let mut socket = Connection::new(relays.clone());
        socket.receive(&[WATCH, 1]).unwrap();
        let first = socket.next().await;
        assert_eq!(first[0], SNAPSHOT);
        let value: ahjo_relays_contract::RelaySnapshot =
            serde_json::from_slice(&first[1..]).unwrap();
        assert!(value.relays.is_empty());
        relays
            .store
            .create_relay("example", "Example", "user")
            .unwrap();
        relays.changed();
        let next = socket.next().await;
        let value: ahjo_relays_contract::RelaySnapshot =
            serde_json::from_slice(&next[1..]).unwrap();
        assert_eq!(value.relays[0].slug, "example");
        socket.receive(&[WATCH, 0]).unwrap();
        assert!(socket.watching.is_none());
        drop(socket);
        drop(relays);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn run_changes_say_which_run_changed_and_nothing_first() {
        use ahjo_relay_engine::{Ledger, RunEvent, project_run};
        let root = ahjo_testkit::fresh_dir("relays-run-changes");
        let coordinator =
            Coordinator::open(&root, RunSettings::default(), Box::new(LabExecutor)).unwrap();
        let relays = Relays {
            store: Store::new(&root),
            coordinator,
            notify_task: None,
            changes: broadcast::channel(32).0,
            resolver: std::sync::Arc::new(NoResolver),
            node: "test".into(),
        };
        let ledger = Ledger::new(root.join("runs/run_test.ndjson"), "run_test");
        ledger
            .create(RunEvent {
                kind: "run_started".into(),
                timestamp: "2026-01-01T00:00:00Z".into(),
                actor: "test".into(),
                relay_id: "relay".into(),
                ..Default::default()
            })
            .unwrap();
        let projection = project_run(&ledger.read().unwrap(), "run_test").unwrap();
        let mut channel = Connection::new(relays);
        channel.receive(&[WATCH_RUN_CHANGES, 1]).unwrap();
        assert!(channel.run_changes.is_some());
        let quiet = std::time::Duration::from_millis(100);
        assert!(
            tokio::time::timeout(quiet, channel.next()).await.is_err(),
            "no first frame: the page reads its runs itself"
        );
        // A change the test sends in the coordinator's place.
        let (tx, rx) = broadcast::channel(2);
        channel.run_changes = Some(rx);
        tx.send(projection.clone()).unwrap();
        let frame = channel.next().await;
        assert_eq!(frame[0], RUN_CHANGED);
        let word: RunChange = serde_json::from_slice(&frame[1..]).unwrap();
        assert_eq!(word.run_id, "run_test");
        assert_eq!(word.status, projection.status);
        // Faster than they were read: some run changed.
        for _ in 0..3 {
            tx.send(projection.clone()).unwrap();
        }
        let word: RunChange = serde_json::from_slice(&channel.next().await[1..]).unwrap();
        assert_eq!(word, RunChange::default());
        channel.receive(&[WATCH_RUN_CHANGES, 0]).unwrap();
        assert!(channel.run_changes.is_none());
        assert!(tx.send(projection).is_err(), "off leaves no one listening");
        assert!(
            tokio::time::timeout(quiet, channel.next()).await.is_err(),
            "off"
        );
        drop(channel);
        std::fs::remove_dir_all(root).unwrap();
    }
    async fn snapshot_discards_older_updates(lagged: bool) {
        use ahjo_relay_engine::{Ledger, RunEvent, project_run};
        let root = ahjo_testkit::fresh_dir("relays-channel-order");
        let coordinator =
            Coordinator::open(&root, RunSettings::default(), Box::new(LabExecutor)).unwrap();
        let relays = Relays {
            store: Store::new(&root),
            coordinator,
            notify_task: None,
            changes: broadcast::channel(32).0,
            resolver: std::sync::Arc::new(NoResolver),
            node: "test".into(),
        };
        let ledger = Ledger::new(root.join("runs/run_test.ndjson"), "run_test");
        let event = |kind: &str| RunEvent {
            kind: kind.into(),
            timestamp: "2026-01-01T00:00:00Z".into(),
            actor: "test".into(),
            relay_id: "relay".into(),
            ..Default::default()
        };
        ledger.create(event("run_started")).unwrap();
        let projection = || project_run(&ledger.read().unwrap(), "run_test").unwrap();
        let old = projection();
        let (tx, rx) = broadcast::channel(2);
        let mut channel = Connection::new(relays);
        channel.runs = Some(rx);
        channel.runs_initial = !lagged;
        tx.send(old.clone()).unwrap();
        if lagged {
            tx.send(old.clone()).unwrap();
            tx.send(old).unwrap();
        }
        ledger.append(event("card_started")).unwrap();
        let frame = channel.next().await;
        assert_eq!(frame[0], RUNS_SNAPSHOT);
        let snapshot: serde_json::Value = serde_json::from_slice(&frame[1..]).unwrap();
        assert_eq!(snapshot[0]["event_count"], 2);
        ledger.append(event("run_succeeded")).unwrap();
        tx.send(projection()).unwrap();
        let frame = tokio::time::timeout(std::time::Duration::from_secs(1), channel.next())
            .await
            .unwrap();
        let update: serde_json::Value = serde_json::from_slice(&frame[1..]).unwrap();
        assert_eq!(update[0]["event_count"], 3);
        assert_eq!(update[0]["status"], "succeeded");
        drop(channel);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[tokio::test]
    async fn initial_snapshot_does_not_regress_to_queued_updates() {
        snapshot_discards_older_updates(false).await;
    }
    #[tokio::test]
    async fn lag_snapshot_does_not_regress_to_queued_updates() {
        snapshot_discards_older_updates(true).await;
    }
}

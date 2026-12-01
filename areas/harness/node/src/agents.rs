//! Saved-agent commands use the relay engine's shared agent store.

use std::{path::PathBuf, sync::Arc};

use ahjo_core::Error;
use ahjo_harness_contract::agents::{
    CreateSavedAgent, DeleteSavedAgent, DeletedSavedAgent, EditSavedAgent, EditedSavedAgent,
    ListSavedAgents, ListedSavedAgents, RecordSavedAgent, ShowSavedAgent, ShownSavedAgent,
};
use ahjo_node_kit::{Command, Effect};
use ahjo_relay_engine::{Harnesses, SavedAgentStore};
use ahjo_relay_model::SavedAgent;

pub struct Service {
    store: SavedAgentStore,
    codex_home: Option<PathBuf>,
}

impl Service {
    pub fn new(root: PathBuf, codex_home: Option<PathBuf>) -> Result<Self, Error> {
        let store = ahjo_relay_engine::Store::new(root).saved_agents();
        store.upgrade()?;
        Ok(Self { store, codex_home })
    }

    fn list(&self, node: String) -> Result<ListedSavedAgents, Error> {
        let (agents, unreadable) = self.store.list()?;
        let harnesses = self
            .codex_home
            .as_deref()
            .map_or_else(Harnesses::from_host, Harnesses::from_codex_home);
        Ok(ListedSavedAgents {
            node,
            agents,
            unreadable,
            harnesses: harnesses.catalog(),
            effort_policy: Harnesses::effort_policy(),
        })
    }

    fn show(&self, input: ShowSavedAgent, node: String) -> Result<ShownSavedAgent, Error> {
        let edit = self.store.agent_edit(&input.agent)?;
        let usage = self.store.usage(&input.agent)?;
        Ok(ShownSavedAgent {
            node,
            agent: edit.agent,
            etag: edit.etag,
            usage,
        })
    }

    fn create(&self, input: CreateSavedAgent, node: String) -> Result<EditedSavedAgent, Error> {
        let edit = self.store.create(SavedAgent {
            schema: ahjo_relay_model::SAVED_AGENT_SCHEMA,
            id: input.id,
            name: input.name,
            instructions: input.instructions,
            harness: input.harness,
            model: input.model,
            effort: input.effort,
            track_record: Vec::new(),
        })?;
        Ok(EditedSavedAgent {
            node,
            agent: edit.agent,
            etag: edit.etag,
        })
    }

    fn edit(&self, input: EditSavedAgent, node: String) -> Result<EditedSavedAgent, Error> {
        let current = self.store.agent_edit(&input.agent)?;
        let etag = input.etag.as_deref().unwrap_or(&current.etag);
        let mut agent = current.agent;
        if let Some(name) = input.name {
            agent.name = name;
        }
        if let Some(instructions) = input.instructions {
            agent.instructions = instructions;
        }
        if let Some(harness) = input.harness {
            agent.harness = harness;
        }
        if let Some(model) = input.model {
            agent.model = model;
        }
        if let Some(effort) = input.effort {
            agent.effort = effort;
        }
        if let Some(track_record) = input.track_record {
            agent.track_record = track_record;
        }
        let edit = self.store.edit(&input.agent, etag, agent)?;
        Ok(EditedSavedAgent {
            node,
            agent: edit.agent,
            etag: edit.etag,
        })
    }

    fn record(&self, input: RecordSavedAgent, node: String) -> Result<EditedSavedAgent, Error> {
        let by = match input.by.unwrap_or_default().trim() {
            "" => "agent:ahjo".to_owned(),
            name if name.starts_with("agent:") || name.starts_with("human:") => name.to_owned(),
            name => format!("agent:{name}"),
        };
        let edit = self.store.record(&input.agent, &by, &input.text)?;
        Ok(EditedSavedAgent {
            node,
            agent: edit.agent,
            etag: edit.etag,
        })
    }

    fn delete(&self, input: DeleteSavedAgent, node: String) -> Result<DeletedSavedAgent, Error> {
        let current = self.store.agent_edit(&input.agent)?;
        let etag = input.etag.as_deref().unwrap_or(&current.etag);
        self.store.delete(&input.agent, etag)?;
        Ok(DeletedSavedAgent {
            node,
            agent: input.agent,
        })
    }
}

pub fn commands(service: Arc<Service>, node: String) -> Vec<Command> {
    let list_service = service.clone();
    let list_node = node.clone();
    let list = Command::for_request(Effect::Reads, move |_: ListSavedAgents| {
        let service = list_service.clone();
        let node = list_node.clone();
        async move { service.list(node) }
    });
    let show_service = service.clone();
    let show_node = node.clone();
    let show = Command::for_request(Effect::Reads, move |input: ShowSavedAgent| {
        let service = show_service.clone();
        let node = show_node.clone();
        async move { service.show(input, node) }
    });
    let create_service = service.clone();
    let create_node = node.clone();
    let create = Command::for_request(Effect::Writes, move |input: CreateSavedAgent| {
        let service = create_service.clone();
        let node = create_node.clone();
        async move { service.create(input, node) }
    });
    let edit_service = service.clone();
    let edit_node = node.clone();
    let edit = Command::for_request(Effect::Sets, move |input: EditSavedAgent| {
        let service = edit_service.clone();
        let node = edit_node.clone();
        async move { service.edit(input, node) }
    });
    let record_service = service.clone();
    let record_node = node.clone();
    let record = Command::for_request(Effect::Writes, move |input: RecordSavedAgent| {
        let service = record_service.clone();
        let node = record_node.clone();
        async move { service.record(input, node) }
    });
    let delete = Command::for_request(Effect::Destroys, move |input: DeleteSavedAgent| {
        let service = service.clone();
        let node = node.clone();
        async move { service.delete(input, node) }
    });
    vec![list, show, create, edit, record, delete]
}

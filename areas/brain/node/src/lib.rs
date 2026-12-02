//! Brain corpus, search, and commands.
pub mod brain;
mod commands;

use ahjo_core::TypedCommand;
use ahjo_node_kit::{Area, Built, Command, Listing, Setup};
use anyhow::Result;
use serde::Deserialize;
use std::{path::PathBuf, sync::Arc};

pub const LISTING: Listing = Listing {
    name: "brain",
    kinds: &[],
    commands: &[
        ahjo_brain_contract::commands::BrainSearch::NAME,
        ahjo_brain_contract::commands::BrainRead::NAME,
        ahjo_brain_contract::commands::BrainWrite::NAME,
        ahjo_brain_contract::commands::BrainDelete::NAME,
        ahjo_brain_contract::commands::BrainListCollections::NAME,
        ahjo_brain_contract::commands::BrainListChanges::NAME,
        ahjo_brain_contract::commands::BrainListFiles::NAME,
        ahjo_brain_contract::commands::BrainReadTexts::NAME,
        ahjo_brain_contract::commands::BrainListCollection::NAME,
        ahjo_brain_contract::commands::BrainSend::NAME,
    ],
    build: &build,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Section {
    corpus: Option<PathBuf>,
    citadel: Option<String>,
    author: Option<String>,
}

pub fn build(setup: &Setup) -> Result<Built> {
    let section: Section = setup.config.section("brain")?;
    let corpus = section.corpus.as_ref().map(|p| setup.config.path(p));
    let brain = brain::Brain::new(corpus.as_deref(), section.citadel.as_deref())?
        .with_author(section.author.as_deref())?;
    let node = setup.node.id.to_string();
    Built::then(move |provided| {
        Ok(Arc::new(BrainArea {
            brain: Arc::new(brain),
            node,
            sessions: provided.get::<dyn ahjo_term::Sessions>().ok(),
        }) as Arc<dyn Area>)
    })
}
struct BrainArea {
    brain: Arc<brain::Brain>,
    node: String,
    sessions: Option<Arc<dyn ahjo_term::Sessions>>,
}
impl Area for BrainArea {
    fn commands(&self) -> Vec<Command> {
        commands::commands(self.brain.clone(), self.node.clone(), self.sessions.clone())
    }
}

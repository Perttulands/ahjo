//! The relay state directory of a node, and its agents beside it:
//!
//! ```text
//! <node>/relays/relays/<slug>.relay.toml
//!               comments/<slug>.comments.toml
//!               layout/<slug>.layout.toml
//! <node>/agents/<id>.toml
//! ```
//!
//! Any of these directories and files may be a symlink, for example to a
//! relay kept in a repository. One file that cannot be read never hides the
//! rest: it is listed as broken, with the reason.

use ahjo_relay_model::{Comments, Layout, Relay, RelayListing};
use std::path::{Path, PathBuf};

use crate::Error;
use crate::SavedAgentStore;
use crate::links::{list_names, read_definition};

const RELAY_SUFFIX: &str = ".relay.toml";

#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Store {
        Store { root: root.into() }
    }

    /// Where a node keeps its relays and runs: `relays` in the node's own
    /// folder, the one place every area reads it from.
    pub fn root_in(node_dir: &Path) -> PathBuf {
        node_dir.join("relays")
    }

    /// Moves the relay folder and agents an older Ahjo left in the node's
    /// folder into place, before an area reads them (`state_upgrade`), then
    /// brings every stored relay, layout and comments file to the current
    /// schema (`stored_upgrade`).
    pub fn upgrade_in(node_dir: &Path) -> Result<(), Error> {
        crate::state_upgrade::upgrade(node_dir)?;
        let store = Store::new(Self::root_in(node_dir));
        // A relay's upgrade reads its seats' agents in their own shape.
        store.saved_agents().upgrade()?;
        crate::stored_upgrade::upgrade(store.root());
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The agents, in `agents` beside this folder.
    pub fn saved_agents(&self) -> SavedAgentStore {
        SavedAgentStore::new(beside(&self.root, "agents"))
    }

    /// Every relay file by slug, the unreadable ones marked broken.
    pub fn list_relays(&self) -> Result<Vec<RelayListing>, Error> {
        let names = list_names(&self.root.join("relays"), RELAY_SUFFIX)?;
        Ok(names
            .into_iter()
            .map(|slug| match self.read_relay(&slug) {
                Ok(relay) => RelayListing {
                    steps: relay.steps.len() + relay.gates.len(),
                    id: relay.id,
                    title: relay.title,
                    rev: Some(relay.rev),
                    broken: None,
                    slug,
                },
                Err(err) => RelayListing {
                    slug,
                    id: String::new(),
                    title: String::new(),
                    rev: None,
                    steps: 0,
                    broken: Some(if err.code == "broken_link" {
                        err.message
                    } else {
                        format!("{}: {}", err.code, err.message)
                    }),
                },
            })
            .collect())
    }

    pub fn read_relay(&self, slug: &str) -> Result<Relay, Error> {
        Relay::parse(&self.read_named("relays", slug, RELAY_SUFFIX)?)
    }

    /// The slug of the one relay whose slug or id is `selector`.
    pub fn resolve(&self, selector: &str) -> Result<String, Error> {
        check_slug(selector)?;
        let listings = self.list_relays()?;
        let matches: Vec<_> = (listings.iter())
            .filter(|listing| {
                listing.slug == selector || (!listing.id.is_empty() && listing.id == selector)
            })
            .collect();
        match matches.as_slice() {
            [listing] => Ok(listing.slug.clone()),
            [] => Err(Error::new(
                "not_found",
                format!("no relay {selector:?}; ahjo relay list shows them"),
            )),
            many => Err(Error::new(
                "ambiguous_selector",
                format!("relay {selector:?} matched {} relays", many.len()),
            )),
        }
    }

    /// A relay's comments; empty when it has none, or when its comments
    /// belong to a relay of another id.
    pub fn read_comments(&self, slug: &str) -> Result<Comments, Error> {
        let relay = self.read_relay(slug)?;
        match self.read_named("comments", slug, ".comments.toml") {
            Err(error) if error.code == "not_found" => Ok(Comments::empty(&relay.id)),
            Err(err) => Err(err),
            Ok(text) => {
                let comments = Comments::parse(&text)?;
                Ok(if comments.relay_id == relay.id {
                    comments
                } else {
                    Comments::empty(&relay.id)
                })
            }
        }
    }

    /// Where a relay's comments are kept.
    pub(crate) fn comments_path(&self, slug: &str) -> PathBuf {
        self.root
            .join("comments")
            .join(format!("{slug}.comments.toml"))
    }

    /// A relay's layout, or `None` when it has not been laid out.
    pub fn read_layout(&self, slug: &str) -> Result<Option<Layout>, Error> {
        match self.read_named("layout", slug, ".layout.toml") {
            Err(error) if error.code == "not_found" => Ok(None),
            Err(err) => Err(err),
            Ok(text) => Layout::parse(&text).map(Some),
        }
    }

    fn read_named(&self, dir: &str, slug: &str, suffix: &str) -> Result<String, Error> {
        check_slug(slug)?;
        read_definition(&self.root.join(dir).join(format!("{slug}{suffix}")))
    }
}

/// The folder `name` beside `dir`, in the same parent: a node's relays and
/// agents stand side by side in its folder.
pub(crate) fn beside(dir: &Path, name: &str) -> PathBuf {
    dir.parent().unwrap_or(dir).join(name)
}

/// A slug names one file in its directory.
pub(crate) fn check_slug(slug: &str) -> Result<(), Error> {
    if slug.is_empty() || slug.contains(['/', '\\']) || slug.contains("..") || slug == "." {
        return Err(Error::new("invalid_name", format!("relay slug {slug:?}")));
    }
    Ok(())
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    (!home.is_empty()).then(|| PathBuf::from(home))
}

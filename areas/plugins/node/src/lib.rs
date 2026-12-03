//! The plugins area, the node's side (ADR 0007): the plugins its config
//! names, and showing one in the open Swarm app's panel.
//!
//! `[plugins]` holds a table per plugin, named by its key, with the address
//! of the page its program serves as the app's computer reaches it:
//!
//! ```toml
//! [plugins.totem]
//! page = "http://127.0.0.1:8417/"
//! ```
//!
//! The node never starts, stops or watches a plugin's program. A plugin
//! with no page, a page that is not an http or https address, or a key the
//! table does not have stops the node, as any config typo does.

use std::collections::BTreeMap;
use std::sync::Arc;

use ahjo_core::{Error, commands::ViewOpen};
use ahjo_node_kit::{Area, Built, Command, Commands, Effect, Listing, Setup};
use ahjo_plugins_contract::{AREA, Plugin, PluginList, PluginOpen, PluginOpened, PluginsListed};
use serde::Deserialize;

pub const LISTING: Listing = Listing {
    name: AREA,
    kinds: &[],
    commands: ahjo_plugins_contract::NAMES,
    build: &build,
};

/// One plugin's table in `[plugins]`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    page: String,
}

pub fn build(setup: &Setup) -> anyhow::Result<Built> {
    let sections: BTreeMap<String, Section> = setup.config.section(AREA)?;
    let plugins = sections
        .into_iter()
        .map(|(name, section)| checked(name, section.page))
        .collect::<Result<Vec<_>, _>>()?;
    Built::now(Plugins {
        plugins: Arc::new(plugins),
        commands: setup.commands.clone(),
    })
}

/// A plugin as the config names it, refused when its name or page could
/// not be used.
fn checked(name: String, page: String) -> Result<Plugin, Error> {
    let bad = |why: String| Error::new("bad_config", format!("[plugins.{name}]: {why}"));
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(bad(
            "a plugin's name is letters, digits, - and _".to_string()
        ));
    }
    let host = page
        .strip_prefix("http://")
        .or_else(|| page.strip_prefix("https://"))
        .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
    match host {
        Some(host) if !host.is_empty() => Ok(Plugin { name, page }),
        _ => Err(bad(format!(
            "page is the http or https address of the page the plugin serves, not {page:?}"
        ))),
    }
}

struct Plugins {
    plugins: Arc<Vec<Plugin>>,
    commands: Commands,
}

impl Area for Plugins {
    fn commands(&self) -> Vec<Command> {
        let listed = self.plugins.clone();
        let opened = self.plugins.clone();
        let commands = self.commands.clone();
        vec![
            Command::for_request(Effect::Reads, move |_: PluginList| {
                let plugins = listed.as_ref().clone();
                async move { Ok(PluginsListed { plugins }) }
            }),
            Command::for_request(Effect::Sets, move |args: PluginOpen| {
                let found = find(&opened, &args.name).cloned();
                let commands = commands.clone();
                async move { open(&commands, found?).await }
            }),
        ]
    }
}

/// Shows `plugin` in the open app's panel, through view control.
async fn open(commands: &Commands, plugin: Plugin) -> Result<PluginOpened, Error> {
    let view = commands
        .call(
            AREA,
            &ViewOpen {
                page: AREA.into(),
                plugin: Some(plugin.name.clone()),
                ..ViewOpen::default()
            },
        )
        .await?;
    Ok(PluginOpened {
        plugin,
        page: view.page,
    })
}

/// The plugin a name means: its own name in any case, or else the one
/// plugin whose name starts with it, or else the one that holds it.
pub fn find<'a>(plugins: &'a [Plugin], name: &str) -> Result<&'a Plugin, Error> {
    let wanted = name.trim().to_lowercase();
    let named = |test: &dyn Fn(&str) -> bool| -> Vec<&'a Plugin> {
        plugins
            .iter()
            .filter(|p| test(&p.name.to_lowercase()))
            .collect()
    };
    if plugins.is_empty() {
        return Err(Error::new(
            "no_plugins",
            "The node's config names no plugin: add [plugins.<name>] with page = \"<address>\" \
             to its config.toml (ahjo config show says where) and restart it.",
        ));
    }
    if !wanted.is_empty() {
        for matching in [
            named(&|n| n == wanted),
            named(&|n| n.starts_with(&wanted)),
            named(&|n| n.contains(&wanted)),
        ] {
            match matching.as_slice() {
                [one] => return Ok(one),
                [] => continue,
                several => {
                    let names: Vec<&str> = several.iter().map(|p| p.name.as_str()).collect();
                    return Err(Error::new(
                        "ambiguous",
                        format!(
                            "{name} could be {}; give more of the name",
                            names.join(" or ")
                        ),
                    ));
                }
            }
        }
    }
    let names: Vec<&str> = plugins.iter().map(|p| p.name.as_str()).collect();
    Err(Error::new(
        "unknown_plugin",
        format!("No plugin {name:?}; the plugins are {}.", names.join(", ")),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(name: &str) -> Plugin {
        Plugin {
            name: name.into(),
            page: "http://127.0.0.1:1/".into(),
        }
    }

    #[test]
    fn a_natural_name_finds_its_plugin() {
        let plugins = [plugin("totem"), plugin("gallery"), plugin("korpi-tools")];
        assert_eq!(find(&plugins, "Totem").unwrap().name, "totem");
        assert_eq!(find(&plugins, "gal").unwrap().name, "gallery");
        assert_eq!(find(&plugins, "tools").unwrap().name, "korpi-tools");
        assert_eq!(find(&plugins, "desk").unwrap_err().code, "unknown_plugin");
        let two = [plugin("korpi-map"), plugin("korpi-tools")];
        assert_eq!(find(&two, "korpi").unwrap_err().code, "ambiguous");
        assert_eq!(find(&[], "totem").unwrap_err().code, "no_plugins");
    }

    #[test]
    fn a_page_is_an_http_address() {
        assert!(checked("totem".into(), "http://127.0.0.1:8417/".into()).is_ok());
        assert!(checked("t".into(), "https://example.test".into()).is_ok());
        for page in ["127.0.0.1:8417", "file:///c/x.html", "http://", "http:///x"] {
            let refused = checked("totem".into(), page.into()).unwrap_err();
            assert_eq!(refused.code, "bad_config", "{page}");
            assert!(
                refused.message.contains("[plugins.totem]"),
                "{}",
                refused.message
            );
        }
        assert!(checked("to tem".into(), "http://a/".into()).is_err());
    }
}

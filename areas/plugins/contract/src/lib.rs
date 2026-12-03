//! The plugins area's wire types (ADR 0007): the plugins the node's config
//! names in `[plugins]`, and showing one in the open Swarm app's panel.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The area's name, its config section and the page that shows a plugin.
pub const AREA: &str = "plugins";

/// What `view_open` reveals on the plugins page: a plugin by its name.
pub const REVEAL: &str = "plugin";

/// List the plugins the node's config names in [plugins]: other projects' programs whose page Swarm shows in its panel.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginList {}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct PluginsListed {
    pub plugins: Vec<Plugin>,
}

/// A plugin as the config names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Plugin {
    /// Its name, the key of its table in [plugins].
    pub name: String,
    /// The address of the page its program serves, as the app's computer reaches it.
    pub page: String,
}

/// Show a plugin's page in the open Swarm app's panel, beside the page it shows.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginOpen {
    /// The plugin's name, as plugin list gives it.
    pub name: String,
}

/// The plugin shown, and the page the app shows beside it.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct PluginOpened {
    pub plugin: Plugin,
    /// The page the app shows, with the plugin in its panel.
    pub page: Option<String>,
}

ahjo_core::typed_commands! {
    names NAMES;
    PluginList => "plugin_list", PluginsListed;
    PluginOpen => "plugin_open", PluginOpened;
}

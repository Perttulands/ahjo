//! The node's list of areas, which `main` serves and tests check, and
//! installing and upgrading the binary that serves them.

pub mod install;

use ahjo_node_kit::Listing;
use ahjo_node_kit::mcp::ToolSet;

/// The node's areas, in the order they are built. Adding an area adds one
/// line here and one in Cargo.toml.
pub const AREAS: &[Listing] = &[
    ahjo_harness::LISTING,
    ahjo_terminals::LISTING,
    ahjo_scheduled::LISTING,
    ahjo_host::LISTING,
    ahjo_issue::LISTING,
    ahjo_brain::LISTING,
    ahjo_files::LISTING,
    ahjo_relays::LISTING,
    ahjo_overview::LISTING,
];

/// The tool sets the node serves besides its areas' servers, each at
/// `/mcp/<name>`.
pub const TOOL_SETS: &[ToolSet] = &[CHATGPT, ASSISTANT];

/// ChatGPT's: launching a coding agent with a brief and following it, the issues and the host, the images agents leave (screenshots, renders), and the rest of Swarm through `swarm_search`.
/// The brain is left to Context Citadel's own connector, so ChatGPT has one
/// brain interface, not two.
pub const CHATGPT: ToolSet = ToolSet {
    name: "chatgpt",
    output_schemas: true,
    tools: &[
        "project_search",
        "session_launch",
        "session_show",
        "session_reply",
        "session_list",
        "issue_list",
        "issue_search",
        "issue_show",
        "issue_create",
        "host_show",
        "file_list",
        "file_search_paths",
        "file_search",
        "file_read",
        "file_list_images",
        "file_read_image",
        "swarm_search",
        "swarm_read",
        "swarm_change",
    ],
    instructions: "Ahjo Swarm runs coding agents (Codex, Claude Code) in terminal sessions \
        and handles Beads and GitHub issues, relays and services. \
        To hand work to an agent: project_search, then session_launch with a brief that stands \
        on its own; follow with session_show (wait long-polls) and answer with \
        session_reply. The company brain is the Context Citadel app, not this one. \
        swarm_search finds any other Swarm command; run it with swarm_read if it only \
        reads, swarm_change if it changes something.\n\n\
        Every tool runs on the user's machine as the user. A launched session shows in the \
        Swarm app, where the user can watch and type into it; its name is how to follow it \
        later. session_list shows every session, including ones the user started. \
        To read a file: file_search_paths or file_list, then file_read. file_search finds \
        text under a folder. To see a screenshot or render an agent made, file_list_images \
        in the folder it saved to, then file_read_image, which gives the picture itself.",
};

/// A remote assistant's (Grok, Claude): ChatGPT's set plus the brain, since
/// these clients reach the node through one connector. Published as
/// `ahjo.perttuland.dev/mcp/assistant` behind Cloudflare Access (srv-nzg1.3).
pub const ASSISTANT: ToolSet = ToolSet {
    name: "assistant",
    output_schemas: false,
    tools: &[
        "project_search",
        "session_launch",
        "session_show",
        "session_reply",
        "session_list",
        "issue_list",
        "issue_search",
        "issue_show",
        "issue_create",
        "host_show",
        "file_list",
        "file_search_paths",
        "file_search",
        "file_read",
        "file_list_images",
        "file_read_image",
        "brain_search",
        "brain_read",
        "brain_list_collections",
        "brain_list_collection",
        "brain_write",
        "brain_delete",
        "swarm_search",
        "swarm_read",
        "swarm_change",
    ],
    instructions: "Ahjo Swarm runs coding agents (Claude Code, Grok Build, Codex) in terminal \
        sessions, handles Beads and GitHub issues, relays and services, and holds the \
        company brain. To hand work to an agent: project_search, then session_launch with a \
        brief that stands on its own; follow with session_show (wait long-polls) and answer \
        with session_reply. swarm_search finds any other Swarm command; run it with \
        swarm_read if it only reads, swarm_change if it changes something.\n\n\
        Every tool runs on the user's machine as the user. A launched session shows in the \
        Swarm app, where the user can watch and type into it; its name is how to follow it \
        later. session_list shows every session, including ones the user started. \
        brain_search and brain_read find what we already know; brain_write saves a page \
        and brain_delete retires one. \
        To browse the brain, brain_list_collections names its collections (projects, \
        knowledge, self) and brain_list_collection lists one's pages with their paths. \
        To read a file: file_search_paths or file_list, then file_read. file_search finds \
        text under a folder. To see a screenshot or render an agent made, file_list_images \
        in the folder it saved to, then file_read_image, which gives the picture itself.",
};

/// The binary's own first words, which no area's command noun may take.
pub const VERBS: &[&str] = &[
    "serve",
    "mcp",
    "hook",
    "kinds",
    "help",
    "install",
    "upgrade",
    "uninstall",
    "version",
];

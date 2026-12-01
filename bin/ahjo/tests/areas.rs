//! The node's real list of areas holds together: no two share a name, a
//! frame kind or a command, none takes a reserved kind or one of the
//! binary's own verbs, `ahjo kinds` prints who owns which kinds, the
//! shipped skill names every command and its examples only real verbs and
//! flags, and no word the glossaries avoid is in
//! what people and agents read (`words`). A scratch node supplies the
//! schemas, the help and the tools' descriptions.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::net::SocketAddr;
use std::process::Command;

#[cfg(unix)]
use ahjo_testkit::{process::Node, tmux::Server};
#[cfg(unix)]
use serde_json::{Value, json};
#[cfg(unix)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use ahjo_node_kit::listing;

mod words;

#[test]
fn the_listed_areas_do_not_conflict() {
    listing::check(ahjo::AREAS).unwrap();
    ahjo_node_kit::mcp::check(ahjo::TOOL_SETS, ahjo::AREAS).unwrap();
    for area in ahjo::AREAS {
        for command in area.commands {
            let noun = command.split('_').next().unwrap();
            assert!(
                !ahjo::VERBS.contains(&noun),
                "{}'s command {command} takes the binary's verb {noun}",
                area.name
            );
        }
    }
}

#[test]
fn ahjo_kinds_prints_the_table_of_the_listed_areas() {
    let out = Command::new(env!("CARGO_BIN_EXE_ahjo"))
        .arg("kinds")
        .output()
        .unwrap();
    assert!(out.status.success());
    let printed = String::from_utf8(out.stdout).unwrap();
    assert_eq!(printed, listing::kinds_table(ahjo::AREAS));
    for area in ahjo::AREAS.iter().filter(|a| !a.kinds.is_empty()) {
        assert!(
            printed
                .lines()
                .any(|l| l.ends_with(&format!("  {}", area.name))),
            "{} has no row in\n{printed}",
            area.name
        );
    }
    assert!(printed.contains("the node's hello"), "{printed}");
}

/// An agent learns Ahjo's commands from `skills/ahjo`: a command the skill
/// does not name is one no agent will find.
#[test]
fn the_ahjo_skill_names_every_command() {
    let skill = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/ahjo");
    let mut text = std::fs::read_to_string(skill.join("SKILL.md")).unwrap();
    for file in std::fs::read_dir(skill.join("references")).unwrap() {
        text.push_str(&std::fs::read_to_string(file.unwrap().path()).unwrap());
    }
    let commands = ahjo::AREAS
        .iter()
        .flat_map(|area| area.commands.iter())
        .chain(ahjo_node_kit::own::COMMANDS);
    let unnamed: Vec<String> = commands
        .map(|command| {
            let (noun, verb) = command.split_once('_').unwrap();
            format!("`ahjo {noun} {}`", verb.replace('_', "-"))
        })
        .filter(|written| !text.contains(written))
        .collect();
    assert!(
        unnamed.is_empty(),
        "skills/ahjo names no {}: add each to skills/ahjo/references/commands.md, and to \
         SKILL.md what an agent should know about it",
        unnamed.join(", ")
    );
}

/// Every example in `skills/ahjo` names a noun, a verb and flags the node
/// has: an `ahjo …` line in a code block, a code span that starts with
/// `ahjo`, or one that starts with a noun and a verb, as in `run show
/// --seats`. A command's flags are its input schema's fields; the binary's
/// own verbs take what `ahjo help` gives them.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_ahjo_skills_examples_name_real_commands_and_flags() {
    let Some((tmux, node)) = fresh_node("ahjo-examples") else {
        return;
    };
    let mut flags: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    let listed = rpc(node.address, "/mcp", "tools/list").await;
    for tool in listed["tools"].as_array().unwrap() {
        let (noun, verb) = tool["name"].as_str().unwrap().split_once('_').unwrap();
        let fields = tool["inputSchema"]["properties"].as_object();
        flags.insert(
            (noun.to_owned(), verb.replace('_', "-")),
            fields
                .into_iter()
                .flat_map(|fields| fields.keys())
                .map(|f| f.replace('_', "-"))
                .collect(),
        );
    }
    let help = Command::new(env!("CARGO_BIN_EXE_ahjo"))
        .arg("help")
        .arg("--node")
        .arg(node.address.to_string())
        .env("HOME", tmux.dir())
        .env("XDG_CONFIG_HOME", tmux.dir().join("xdg"))
        .output()
        .unwrap();
    let help = String::from_utf8(help.stdout).unwrap();
    let mut own: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in help.lines() {
        let mut words = line.split_whitespace();
        if words.next() == Some("ahjo") {
            let verb = words.next().unwrap().to_owned();
            let taken = words
                .flat_map(|w| w.split(['[', '|', ']']))
                .filter_map(|w| w.strip_prefix("--"))
                .map(str::to_owned);
            own.entry(verb).or_default().extend(taken);
        }
    }
    for verb in ahjo::VERBS {
        assert!(
            own.contains_key(*verb),
            "ahjo help names no {verb}:\n{help}"
        );
    }

    let skill = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/ahjo");
    let mut files = vec![skill.join("SKILL.md")];
    for file in std::fs::read_dir(skill.join("references")).unwrap() {
        files.push(file.unwrap().path());
    }
    let mut found = Vec::new();
    let mut checked = 0;
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        for example in examples(&std::fs::read_to_string(&file).unwrap()) {
            let words = shell_words(&example);
            let words = words
                .strip_prefix(&["ahjo".to_owned()][..])
                .unwrap_or(&words);
            let Some(first) = words.first().filter(|w| !w.starts_with(['<', '-'])) else {
                continue;
            };
            let (taken, used) = if let Some(taken) = own.get(first) {
                (taken.clone(), &words[1..])
            } else if flags.keys().any(|(noun, _)| noun == first) {
                let Some(verb) = words.get(1).filter(|w| !w.starts_with(['<', '-'])) else {
                    continue;
                };
                match flags.get(&(first.clone(), verb.clone())) {
                    Some(taken) => (taken.clone(), &words[2..]),
                    None => {
                        found.push(format!("{name}: `{example}`: {first} has no verb {verb}"));
                        continue;
                    }
                }
            } else {
                if example.starts_with("ahjo ") {
                    found.push(format!("{name}: `{example}`: no noun or verb {first}"));
                }
                continue;
            };
            checked += 1;
            for word in used {
                let Some(flag) = word.strip_prefix("--") else {
                    continue;
                };
                let flag = flag.split('=').next().unwrap();
                let known = |f: &str| {
                    ["json", "node", "help", ""].contains(&f) || taken.iter().any(|t| t == f)
                };
                if !known(flag) && !flag.strip_prefix("no-").is_some_and(known) {
                    found.push(format!("{name}: `{example}`: no flag --{flag}"));
                }
            }
        }
    }
    assert!(checked > 50, "only {checked} examples read");
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The examples in Markdown: each line of a code block that starts with
/// `ahjo`, and each code span.
#[cfg(unix)]
fn examples(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut block = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            block = !block;
        } else if block {
            if line.trim_start().starts_with("ahjo ") {
                out.push(line.trim().to_owned());
            }
        } else {
            out.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    out
}

/// An example's words as a shell reads them, up to a redirection, pipe or
/// next command standing as a word of its own (a `<placeholder>` has one).
#[cfg(unix)]
fn shell_words(example: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut depth = 0;
    let mut chars = example.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q && depth == 0 => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (_, '$') if chars.peek() == Some(&'(') => {
                depth += 1;
                word.push(c);
            }
            (_, ')') if depth > 0 => {
                depth -= 1;
                word.push(c);
            }
            (None, c) if c.is_whitespace() && depth == 0 => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, '>' | '|' | ';' | '&') if depth == 0 && word.is_empty() => break,
            (_, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

// Shared verbs and the domain actions exposed by `ahjo help --all`.
const VERBS: &[&str] = &[
    "list",
    "show",
    "read",
    "create",
    "edit",
    "delete",
    "abort",
    "apply",
    "approve",
    "arrange",
    // For swarm_change only (settled 2026-12-01, desk AH24): a command
    // that changes something says how, with one of the verbs here.
    "change",
    "copy",
    "diff",
    "export",
    "land",
    "launch",
    "link",
    "move",
    "open",
    "pause",
    "pick",
    // Adds an entry to a saved agent's track record (agent_record).
    "record",
    "reject",
    "reply",
    "resolve",
    "restart",
    "resume",
    "run",
    "search",
    "send",
    "start",
    "stop",
    "sync",
    "validate",
    "wait",
    "write",
    "edit_hook",
    "create_hook",
    "delete_hook",
    "switch_hook",
    "edit_setting",
    "list_launch_flags",
    "list_folders",
    "list_windows",
    "send_keys",
    "edit_mouse",
    "mark_seen",
    "read_snapshot",
    "search_snapshot",
    "list_collections",
    "list_changes",
    "list_files",
    "read_texts",
    "list_collection",
    "search_paths",
    "create_folder",
    "list_recent",
    "list_images",
    "read_image",
    "stat",
    "show_transfer",
    "list_repositories",
    "list_archives",
    "list_examples",
    "list_history",
    "list_comments",
    "delete_archive",
    "show_shape",
    "show_quota",
];

#[test]
fn command_names_use_the_vocabulary_and_each_noun_has_one_owner() {
    let listings = ahjo::AREAS
        .iter()
        .map(|area| (area.name, area.commands))
        .chain([
            ("node", ahjo_node_kit::own::COMMANDS),
            ("tool set", ahjo_node_kit::mcp::SET_TOOLS),
        ]);
    let mut owners = BTreeMap::new();
    let mut found = Vec::new();
    for (area, commands) in listings {
        for &command in commands {
            let Some((noun, verb)) = command.split_once('_') else {
                found.push(format!("{area}: {command} is not noun_verb"));
                continue;
            };
            let relay = area == ahjo_relays::LISTING.name && retired_relay_word(command);
            if !snake_case(command) || retired_word(command) || relay || noun == "formation" {
                found.push(format!("{area}: {command} has an invalid command name"));
            }
            let area_verb =
                area == ahjo_relays::LISTING.name && ahjo_relays::COMMENT_VERBS.contains(&verb);
            if !VERBS.contains(&verb) && !area_verb {
                found.push(format!("{area}: {command} uses an unlisted verb {verb}"));
            }
            if let Some(owner) = owners.insert(noun, area)
                && owner != area
            {
                found.push(format!("{noun} is a noun in both {owner} and {area}"));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

fn snake_case(name: &str) -> bool {
    name.starts_with(|ch: char| ch.is_ascii_lowercase())
        && name.split('_').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn retired_word(name: &str) -> bool {
    let retired = [
        "slot",
        "slots",
        "role",
        "roles",
        "character",
        "characters",
        "device",
        "devices",
        "board",
        "boards",
        "flow",
        "flows",
        "place",
        "places",
        "task",
        "tasks",
        "response",
        "responses",
        "persona",
        "personas",
        "human",
        "humans",
    ];
    name.split('_').any(|word| retired.contains(&word))
        || matches!(
            name,
            "work" | "work_item" | "work_items" | "session_stem" | "home"
        )
}

/// A relay's comments, annotations and replies were its notes, threads and
/// entries. Elsewhere a note stays a note (a harness's, a run's landing),
/// and a host has threads, so these are retired for the relay commands
/// alone.
fn retired_relay_word(name: &str) -> bool {
    let retired = ["note", "notes", "thread", "threads", "entry", "entries"];
    name.split('_').any(|word| retired.contains(&word))
}

/// A command of the relays area that is about relays themselves, not runs.
#[cfg(unix)]
fn relays_command(command: &str) -> bool {
    ahjo_relays::LISTING.commands.contains(&command) && !command.starts_with("run_")
}

/// Check declared fields even inside arrays, alternatives, maps and definitions.
#[cfg(unix)]
fn schema_names(at: &str, schema: &Value, relay: bool, found: &mut Vec<String>) {
    if let Some(fields) = schema.as_object() {
        for (key, value) in fields {
            match key.as_str() {
                "properties" | "patternProperties" | "$defs" | "definitions"
                | "dependentSchemas" => {
                    for (name, property) in value.as_object().into_iter().flatten() {
                        let path = format!("{at}.{name}");
                        if key == "properties"
                            && (!snake_case(name)
                                || retired_word(name)
                                || relay && retired_relay_word(name))
                        {
                            found.push(format!("{path} is not an allowed property name"));
                        }
                        schema_names(&path, property, relay, found);
                    }
                }
                "items"
                | "additionalItems"
                | "additionalProperties"
                | "contains"
                | "not"
                | "if"
                | "then"
                | "else"
                | "propertyNames"
                | "unevaluatedItems"
                | "unevaluatedProperties" => schema_names(at, value, relay, found),
                "anyOf" | "oneOf" | "allOf" | "prefixItems" => {
                    for branch in value.as_array().into_iter().flatten() {
                        schema_names(at, branch, relay, found);
                    }
                }
                _ => {}
            }
        }
    }
}

/// One JSON-RPC request to `path`: its result.
#[cfg(unix)]
async fn rpc(node: SocketAddr, path: &str, method: &str) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": {} }).to_string();
    let mut stream = tokio::net::TcpStream::connect(node).await.unwrap();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {node}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{path}: {response}");
    let answer: Value = serde_json::from_str(body).unwrap();
    answer["result"].clone()
}

/// What in a JSON schema no client can satisfy or read: an empty `enum`
/// takes no value, a `required` field no property describes, an array
/// without `items`, a type JSON Schema does not have.
#[cfg(unix)]
fn unsatisfiable(at: &str, schema: &Value, found: &mut Vec<String>) {
    const TYPES: &[&str] = &[
        "string", "integer", "number", "boolean", "object", "array", "null",
    ];
    let Some(fields) = schema.as_object() else {
        return found.push(format!("{at} is not a schema"));
    };
    if let Some(choices) = fields.get("enum")
        && choices.as_array().is_none_or(Vec::is_empty)
    {
        found.push(format!("{at} has an empty enum"));
    }
    let types: Vec<&str> = match fields.get("type") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    for kind in &types {
        if !TYPES.contains(kind) {
            found.push(format!("{at} has the type {kind}"));
        }
    }
    if types.contains(&"array") {
        match fields.get("items") {
            Some(items) => unsatisfiable(&format!("{at}[]"), items, found),
            None => found.push(format!("{at} is an array without items")),
        }
    }
    let properties = fields.get("properties").and_then(Value::as_object);
    if let Some(properties) = properties {
        for (name, property) in properties {
            unsatisfiable(&format!("{at}.{name}"), property, found);
        }
    }
    for required in fields
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = required.as_str().unwrap_or_default();
        if !properties.is_some_and(|p| p.contains_key(name)) {
            found.push(format!("{at} requires {name}, which it does not describe"));
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        for (i, branch) in fields
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            unsatisfiable(&format!("{at}.{key}[{i}]"), branch, found);
        }
    }
}

/// A node of the test's own with its own tmux server, no other users, no
/// folders and no relays; `None` where there is no tmux.
#[cfg(unix)]
fn fresh_node(label: &str) -> Option<(Server, Node)> {
    let tmux = Server::start_in(label)?;
    let config = tmux.dir().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[terminals]\nsocket = {:?}\n[files]\nroots = [{:?}]\n",
            tmux.socket_path(),
            tmux.dir()
        ),
    )
    .unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_ahjo"));
    command
        .args(["serve", "--config"])
        .arg(&config)
        .env("HOME", tmux.dir())
        .env("XDG_CONFIG_HOME", tmux.dir().join("xdg"))
        .env("XDG_DATA_HOME", tmux.dir().join("data"))
        .env("XDG_STATE_HOME", tmux.dir().join("state"));
    let node = Node::start(&mut command, "127.0.0.1:0".parse().unwrap());
    Some((tmux, node))
}

/// What the CLI's help and every MCP tool say, their arguments' and answers'
/// descriptions and each tool set's instructions included, uses the
/// glossary's words (`words`).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn help_and_tool_descriptions_say_the_glossary_words() {
    let Some((tmux, node)) = fresh_node("ahjo-words") else {
        return;
    };
    let mut check = words::Check::new();
    for args in [&["help"][..], &["help", "--all"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_ahjo"))
            .args(args)
            .arg("--node")
            .arg(node.address.to_string())
            .env("HOME", tmux.dir())
            .env("XDG_CONFIG_HOME", tmux.dir().join("xdg"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let help = String::from_utf8(out.stdout).unwrap();
        check.text(&format!("ahjo {}", args.join(" ")), 1, &help);
    }
    let mut seen = std::collections::BTreeSet::new();
    let paths = std::iter::once("/mcp".to_owned()).chain(
        ahjo::TOOL_SETS
            .iter()
            .map(|set| format!("/mcp/{}", set.name)),
    );
    for path in paths {
        let listed = rpc(node.address, &path, "tools/list").await;
        for tool in listed["tools"].as_array().unwrap() {
            let name = format!("{path} {}", tool["name"].as_str().unwrap());
            descriptions(&name, tool, &mut seen, &mut check);
        }
        let said = rpc(node.address, &path, "initialize").await;
        check.text(&path, 1, said["instructions"].as_str().unwrap_or_default());
    }
    assert!(
        seen.len() > 100,
        "too few descriptions read: {}",
        seen.len()
    );
    let found = check.finish(&["ahjo", "/mcp"]);
    assert!(
        found.is_empty(),
        "{} found:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Checks each title and description in `value` once, wherever it stands.
#[cfg(unix)]
fn descriptions(
    at: &str,
    value: &Value,
    seen: &mut std::collections::BTreeSet<String>,
    check: &mut words::Check,
) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value.as_str() {
                    Some(text) if matches!(key.as_str(), "title" | "description") => {
                        if seen.insert(text.to_owned()) {
                            check.text(at, 1, text);
                        }
                    }
                    _ => descriptions(at, value, seen, check),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                descriptions(at, item, seen, check);
            }
        }
        _ => {}
    }
}

/// Every tool the whole node serves, on `/mcp` and in each tool set, takes
/// arguments a client can give and says whether it changes anything. A
/// fresh node is the hard case: no other users, no folders, no relays.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn every_tool_has_a_satisfiable_schema_and_says_what_it_does() {
    let Some((_tmux, node)) = fresh_node("ahjo-schemas") else {
        return;
    };
    let mut found = Vec::new();
    let paths = std::iter::once("/mcp".to_owned()).chain(
        ahjo::TOOL_SETS
            .iter()
            .map(|set| format!("/mcp/{}", set.name)),
    );
    for path in paths {
        let listed = rpc(node.address, &path, "tools/list").await;
        let tools = listed["tools"].as_array().unwrap();
        assert!(!tools.is_empty(), "{path}");
        for tool in tools {
            let command = tool["name"].as_str().unwrap();
            let name = format!("{path} {command}");
            let relay = relays_command(command);
            if !snake_case(command) || retired_word(command) || relay && retired_relay_word(command)
            {
                found.push(format!("{name} has an invalid command name"));
            }
            for key in ["inputSchema", "outputSchema"] {
                if let Some(schema) = tool.get(key).filter(|schema| schema.is_object()) {
                    schema_names(&format!("{name} {key}"), schema, relay, &mut found);
                } else {
                    found.push(format!("{name} has no {key}"));
                }
            }
            let schema = &tool["inputSchema"];
            if schema["type"] != "object" {
                found.push(format!("{name} takes no object"));
            }
            unsatisfiable(&name, schema, &mut found);
            if !tool["annotations"]["readOnlyHint"].is_boolean() {
                found.push(format!("{name} does not say whether it only reads"));
            }
            if !tool["title"].as_str().is_some_and(|t| !t.is_empty()) {
                found.push(format!("{name} has no title"));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));

    // A set lists its tools in its order, and the part of its instructions
    // a client may show alone stands alone.
    for set in ahjo::TOOL_SETS {
        let path = format!("/mcp/{}", set.name);
        let listed = rpc(node.address, &path, "tools/list").await;
        let names: Vec<&str> = listed["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, set.tools, "{path}");
        let said = rpc(node.address, &path, "initialize").await;
        let first = said["instructions"]
            .as_str()
            .unwrap()
            .split("\n\n")
            .next()
            .unwrap();
        assert!(first.chars().count() <= 512, "{path}: {first}");
    }
}

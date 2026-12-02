//! The node's MCP contract, as a client meets it on the whole binary:
//! what each command does is a reviewed baseline (`effects.txt`), the tool
//! sets' `swarm_read` and `swarm_change` run the command they name and
//! keep its outcome, and the protocol says a command's failure as a tool
//! result but an unknown tool as a JSON-RPC error. Every answer here is
//! also checked against its output schema (`check-outputs`).
#![cfg(unix)]

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::process::Command;

use ahjo_testkit::{process::Node, tmux::Server};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Set to regenerate `tests/effects.txt` from what the node lists.
const BLESS: &str = "AHJO_BLESS_EFFECTS";

/// A node of the test's own with its own tmux server and one files root,
/// its scratch folder; `None` where there is no tmux.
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

/// One JSON-RPC request to `path`: the whole answer, `result` or `error`.
async fn rpc(node: SocketAddr, path: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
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
    serde_json::from_str(body).unwrap()
}

async fn list(node: SocketAddr, path: &str) -> Vec<Value> {
    let asked = json!({ "_meta": { "ahjo/outputs": true } });
    let answer = rpc(node, path, "tools/list", asked).await;
    answer["result"]["tools"].as_array().unwrap().clone()
}

/// `tools/call` of `tool` on `path`: its result, which must be one.
async fn call(node: SocketAddr, path: &str, tool: &str, arguments: Value) -> Value {
    let params = json!({ "name": tool, "arguments": arguments });
    let answer = rpc(node, path, "tools/call", params).await;
    assert!(answer.get("error").is_none(), "{tool}: {answer}");
    answer["result"].clone()
}

/// The error a failed tool result carries in its text.
fn error_of(result: &Value) -> Value {
    assert_eq!(result["isError"], true, "{result}");
    assert!(result.get("structuredContent").is_none(), "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// What a tool's annotations say it does, in [`ahjo_node_kit::Effect`]'s
/// words; any other combination of hints is no effect.
fn effect(tool: &Value) -> String {
    let hints = &tool["annotations"];
    let word = match (
        &hints["readOnlyHint"],
        &hints["destructiveHint"],
        &hints["idempotentHint"],
    ) {
        (Value::Bool(true), Value::Null, Value::Null) => "reads",
        (Value::Bool(false), Value::Bool(false), Value::Null) => "writes",
        (Value::Bool(false), Value::Bool(false), Value::Bool(true)) => "sets",
        (Value::Bool(false), Value::Bool(true), Value::Null) => "destroys",
        _ => panic!("{}'s annotations name no effect: {hints}", tool["name"]),
    };
    match &hints["openWorldHint"] {
        Value::Bool(true) => format!("{word} open-world"),
        Value::Bool(false) => word.to_owned(),
        other => panic!("{}'s openWorldHint is {other}", tool["name"]),
    }
}

/// Every command's effect and whether it reaches beyond this machine, as
/// MCP clients read them from the annotations, is the reviewed list in
/// `tests/effects.txt`: changing one (ChatGPT asks before a tool that does
/// not only read; a client may retry one that sets) is a visible diff.
#[tokio::test(flavor = "multi_thread")]
async fn every_commands_effect_is_the_reviewed_one() {
    let Some((_tmux, node)) = fresh_node("ahjo-effects") else {
        return;
    };
    let mut listed = String::from(
        "# Each command's effect as its MCP annotations say it, reviewed: reads,\n\
         # writes, sets or destroys (ahjo_node_kit::Effect), and open-world when it\n\
         # reaches beyond this machine. Regenerate with AHJO_BLESS_EFFECTS=1.\n",
    );
    let mut tools = list(node.address, "/mcp").await;
    // The tool sets' own tools, once.
    for set in ahjo::TOOL_SETS {
        for tool in list(node.address, &format!("/mcp/{}", set.name)).await {
            if ahjo_node_kit::mcp::SET_TOOLS.contains(&tool["name"].as_str().unwrap())
                && !tools.iter().any(|t| t["name"] == tool["name"])
            {
                tools.push(tool);
            }
        }
    }
    for tool in &tools {
        writeln!(
            listed,
            "{} {}",
            tool["name"].as_str().unwrap(),
            effect(tool)
        )
        .unwrap();
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/effects.txt");
    if std::env::var_os(BLESS).is_some() {
        std::fs::write(path, &listed).unwrap();
        return;
    }
    let reviewed = std::fs::read_to_string(path).unwrap_or_default();
    if reviewed != listed {
        let mut diff = String::new();
        let (old, new): (Vec<&str>, Vec<&str>) =
            (reviewed.lines().collect(), listed.lines().collect());
        for line in &old {
            if !new.contains(line) {
                writeln!(diff, "- {line}").unwrap();
            }
        }
        for line in &new {
            if !old.contains(line) {
                writeln!(diff, "+ {line}").unwrap();
            }
        }
        panic!(
            "the commands' effects differ from tests/effects.txt:\n{diff}\
             If the change is meant, review each line against what the command does \
             and run this test again with {BLESS}=1."
        );
    }
}

/// A PNG's signature and header, saying it is `width` by `height`.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend(b"\x08\x02\0\0\0");
    bytes
}

/// Each tool set lists its commands as `/mcp` does (the same annotations and
/// output schemas; ChatGPT's set gives those unasked, the assistant's not),
/// and its `swarm_read` and `swarm_change` run the command they name and
/// keep its outcome: the structured result, an error with its code, and an
/// image as image content. Each refuses the other's effect without running
/// the command.
#[tokio::test(flavor = "multi_thread")]
async fn the_tool_sets_relay_to_the_named_command_and_keep_its_outcome() {
    let Some((tmux, node)) = fresh_node("ahjo-sets") else {
        return;
    };
    let address = node.address;
    let root = tmux.dir().to_str().unwrap().to_owned();
    std::fs::create_dir(tmux.dir().join("shots")).unwrap();
    std::fs::write(tmux.dir().join("shots/home.png"), png(4, 3)).unwrap();
    let every = list(address, "/mcp").await;
    for set in ahjo::TOOL_SETS {
        let path = format!("/mcp/{}", set.name);
        let unasked = rpc(address, &path, "tools/list", json!({})).await;
        for tool in unasked["result"]["tools"].as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            assert_eq!(
                tool.get("outputSchema").is_some(),
                set.output_schemas,
                "{path} {name}"
            );
            if let Some(command) = every.iter().find(|c| c["name"] == name) {
                assert_eq!(tool["annotations"], command["annotations"], "{path} {name}");
                if set.output_schemas {
                    assert_eq!(
                        tool["outputSchema"], command["outputSchema"],
                        "{path} {name}"
                    );
                }
            }
        }
        let tools = list(address, &path).await;
        let set_tool = |name: &str| tools.iter().find(|t| t["name"] == name).cloned().unwrap();
        assert_eq!(effect(&set_tool("swarm_read")), "reads", "{path}");
        assert_eq!(effect(&set_tool("swarm_change")), "destroys", "{path}");

        // A result is the command's own.
        let listed = call(address, "/mcp", "file_list", json!({ "path": root })).await;
        let read = json!({ "command": "file_list", "arguments": { "path": root } });
        let relayed = call(address, &path, "swarm_read", read).await;
        assert_eq!(relayed["isError"], false, "{path}: {relayed}");
        assert_eq!(
            relayed["structuredContent"], listed["structuredContent"],
            "{path}"
        );
        assert_eq!(relayed["content"], listed["content"], "{path}");

        // So is an error, with its code.
        let missing = json!({ "path": format!("{root}/not-there") });
        let direct = error_of(&call(address, "/mcp", "file_read", missing.clone()).await);
        let read = json!({ "command": "file_read", "arguments": missing });
        let relayed = error_of(&call(address, &path, "swarm_read", read).await);
        assert_eq!(relayed["code"], direct["code"], "{path}");
        assert_eq!(relayed, direct, "{path}");

        // And an image, as image content and in the structured result.
        let image = json!({ "folder": format!("{root}/shots"), "path": "home.png" });
        let direct = call(address, "/mcp", "file_read_image", image.clone()).await;
        let read = json!({ "command": "file_read_image", "arguments": image });
        let relayed = call(address, &path, "swarm_read", read).await;
        assert_eq!(relayed["content"][1]["type"], "image", "{path}: {relayed}");
        assert_eq!(relayed["content"][1]["mimeType"], "image/png", "{path}");
        assert_eq!(relayed["content"], direct["content"], "{path}");
        assert_eq!(
            relayed["structuredContent"], direct["structuredContent"],
            "{path}"
        );
        assert_eq!(
            relayed["structuredContent"]["image"]["data"], relayed["content"][1]["data"],
            "{path}"
        );

        // swarm_read refuses what changes anything, and runs nothing.
        let folder = tmux.dir().join(format!("made-by-{}", set.name));
        let create = json!({ "path": folder.to_str().unwrap() });
        let read = json!({ "command": "file_create_folder", "arguments": create });
        let refused = error_of(&call(address, &path, "swarm_read", read).await);
        assert_eq!(refused["code"], "not_read_only", "{path}: {refused}");
        assert!(
            !folder.exists(),
            "{path}: swarm_read ran file_create_folder"
        );

        // swarm_change refuses what only reads, and runs what changes.
        let change = json!({ "command": "file_list", "arguments": { "path": root } });
        let refused = error_of(&call(address, &path, "swarm_change", change).await);
        assert_eq!(refused["code"], "read_only", "{path}: {refused}");
        let change = json!({ "command": "file_create_folder", "arguments": create });
        let made = call(address, &path, "swarm_change", change).await;
        assert_eq!(made["isError"], false, "{path}: {made}");
        assert!(
            folder.is_dir(),
            "{path}: swarm_change did not make the folder"
        );
        assert_eq!(made["structuredContent"]["path"], create["path"], "{path}");

        // A command the node does not have is named as such.
        let unknown = json!({ "command": "file_shred", "arguments": {} });
        let refused = error_of(&call(address, &path, "swarm_change", unknown).await);
        assert_eq!(refused["code"], "unknown_command", "{path}: {refused}");
    }
}

/// How a call fails says whose failure it is: an argument the command does
/// not take is the command's error naming the fields it does take, through
/// a set's relay too; a command's failure is a tool result marked isError,
/// which the model reads; a tool the server does not have is a JSON-RPC
/// error (-32602).
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_call_is_a_tool_error_and_an_unknown_tool_a_protocol_error() {
    let Some((tmux, node)) = fresh_node("ahjo-protocol") else {
        return;
    };
    let address = node.address;
    let root = tmux.dir().to_str().unwrap();

    let wrong = json!({ "path": root, "depth": 2 });
    let refused = error_of(&call(address, "/mcp", "file_list", wrong.clone()).await);
    assert_eq!(refused["code"], "invalid_argument", "{refused}");
    let message = refused["message"].as_str().unwrap();
    assert!(message.contains("unknown arguments: depth"), "{message}");
    assert!(message.contains("accepted fields: path"), "{message}");
    let read = json!({ "command": "file_list", "arguments": wrong });
    let relayed = error_of(&call(address, "/mcp/chatgpt", "swarm_read", read).await);
    assert_eq!(relayed, refused);
    let stray = json!({ "command": "file_list", "path": root });
    let refused = error_of(&call(address, "/mcp/chatgpt", "swarm_read", stray).await);
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("accepted fields: command, arguments"),
        "{refused}"
    );

    let missing = json!({ "path": format!("{root}/not-there") });
    let failed = error_of(&call(address, "/mcp", "file_read", missing).await);
    assert!(
        failed["code"].is_string() && failed["message"].is_string(),
        "{failed}"
    );

    for path in ["/mcp", "/mcp/files", "/mcp/chatgpt", "/mcp/assistant"] {
        let params = json!({ "name": "file_shred", "arguments": {} });
        let answer = rpc(address, path, "tools/call", params).await;
        assert!(answer.get("result").is_none(), "{path}: {answer}");
        assert_eq!(answer["error"]["code"], -32602, "{path}: {answer}");
        assert!(
            answer["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("Unknown tool: file_shred"),
            "{path}: {answer}"
        );
    }
}

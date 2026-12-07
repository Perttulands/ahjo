//! `ahjo mcp`: MCP over stdio for agents that start their servers as
//! processes. It relays each line to the local node's `/mcp`, or with areas
//! named to `/mcp/<area>,...`, and prints the answer, so the node serves and
//! logs every call either way. Run by an agent in one of the node's
//! sessions, each tool call names that session ([`crate::from`]).

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use super::http::PATH;

/// Relays stdin to the node at `node` (`addr:port`) until stdin ends: to
/// the servers of `areas`, or every one when none is named.
pub async fn stdio(node: &str, areas: &[String]) -> Result<()> {
    let path = match areas {
        [] => PATH.to_owned(),
        areas => format!("{PATH}/{}", areas.join(",")),
    };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let line = from_here(line).await;
        let answer = match post(node, &path, &line).await {
            Ok(answer) => answer,
            Err(error) => failed(&line, &format!("ahjo node at {node}: {error:#}")),
        };
        if let Some(answer) = answer {
            stdout.write_all(answer.trim_end().as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

/// The node's answer to one message: `None` for a notification's 202. A
/// modern request's error comes with a 400 or 404 and is still the answer.
async fn post(node: &str, path: &str, message: &str) -> Result<Option<String>> {
    let mut stream = TcpStream::connect(node).await.context("connecting")?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {node}\r\nUser-Agent: ahjo-mcp-stdio\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         {}Content-Length: {}\r\nConnection: close\r\n\r\n{message}",
        headers(message),
        message.len()
    );
    stream.write_all(request.as_bytes()).await?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await?;
    let response = String::from_utf8(response).context("the answer is not UTF-8")?;
    let (head, body) = response.split_once("\r\n\r\n").context("no answer")?;
    let status = head.split(' ').nth(1).unwrap_or("");
    match status {
        "200" => Ok(Some(body.to_owned())),
        "202" => Ok(None),
        "400" | "404" if jsonrpc(body) => Ok(Some(body.to_owned())),
        _ => bail!("answered {status}: {}", body.trim()),
    }
}

/// A `tools/call` that names the agent session this relay runs in, if it
/// runs in one ([`crate::from`]); any other message as it is.
async fn from_here(line: String) -> String {
    let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
        return line;
    };
    let meta = &message["params"]["_meta"];
    if message["method"] != "tools/call"
        || !message["params"].is_object()
        || !(meta.is_null() || meta.is_object())
    {
        return line;
    }
    let Some(sender) = crate::from::Session::here().await else {
        return line;
    };
    message["params"]["_meta"][crate::from::META] =
        serde_json::to_value(sender).expect("a session is JSON");
    message.to_string()
}

/// Whether `body` is a JSON-RPC answer.
fn jsonrpc(body: &str) -> bool {
    serde_json::from_str::<Value>(body).is_ok_and(|answer| answer.get("jsonrpc").is_some())
}

/// The headers HTTP carries for a modern message, which stdio has none of:
/// its revision, method and tool, each only when the message has it.
fn headers(message: &str) -> String {
    let Ok(message) = serde_json::from_str::<Value>(message) else {
        return String::new();
    };
    let mut headers = String::new();
    let plain = |value: &str| value.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    let mut add = |name: &str, value: Option<&str>| {
        if let Some(value) = value.filter(|v| plain(v)) {
            headers.push_str(&format!("{name}: {value}\r\n"));
        }
    };
    let protocol = message["params"]["_meta"][super::rpc::PROTOCOL].as_str();
    if protocol.is_some() {
        add("MCP-Protocol-Version", protocol);
        add("Mcp-Method", message["method"].as_str());
        if message["method"] == "tools/call" {
            add("Mcp-Name", message["params"]["name"].as_str());
        }
    }
    headers
}

/// An error answer to `message` if it was a request, so its caller is not
/// left waiting.
fn failed(message: &str, error: &str) -> Option<String> {
    let id = serde_json::from_str::<Value>(message)
        .ok()?
        .get("id")?
        .clone();
    let answer =
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": error } });
    Some(answer.to_string())
}

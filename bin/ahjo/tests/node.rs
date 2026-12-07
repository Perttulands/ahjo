//! The whole binary: `ahjo serve` holding only terminals over a scratch
//! tmux, the CLI over its commands, and `ahjo mcp` relaying stdio. Linux
//! and macOS only; skips without tmux unless `AHJO_REQUIRE_TMUX=1`.
#![cfg(unix)]

use std::net::SocketAddr;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use ahjo_testkit::process::Node;
use ahjo_testkit::tmux::{Server, capture, compile_program, eventually};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const AHJO: &str = env!("CARGO_BIN_EXE_ahjo");

/// An `ahjo serve` whose only section is terminals on `tmux`'s server,
/// with its config folder in `tmux`'s directory.
fn serve(tmux: &Server) -> Node {
    let config = tmux.dir().join("config.toml");
    std::fs::write(
        &config,
        format!("[terminals]\nsocket = {:?}\n", tmux.socket_path()),
    )
    .unwrap();
    let mut command = std::process::Command::new(AHJO);
    command
        .args(["serve", "--config"])
        .arg(&config)
        .env("XDG_CONFIG_HOME", tmux.dir().join("xdg"));
    Node::start(&mut command, "127.0.0.1:0".parse().unwrap())
}

/// `ahjo <args>` against `node`, as the user runs it from a shell outside
/// any agent's session, even when the tests run in one.
async fn ahjo(node: SocketAddr, args: &[&str]) -> Output {
    tokio::process::Command::new(AHJO)
        .args(args)
        .args(["--node", &format!("http://{node}")])
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .output()
        .await
        .unwrap()
}

/// Waits until the node lists session `name` with its panes. A node serves
/// at once and finds its sessions just after; until a command waits for
/// that itself (ahjo-iay), a test that uses one waits here.
async fn listed(node: SocketAddr, name: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = ahjo(node, &["session", "list", "--json"]).await;
        let list: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let ready = list["sessions"].as_array().is_some_and(|all| {
            all.iter()
                .any(|s| s["name"] == name && s["panes"].as_array().is_some_and(|p| !p.is_empty()))
        });
        if ready {
            return;
        }
        assert!(Instant::now() < deadline, "{name} was never listed: {list}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn get(node: SocketAddr, path: &str) -> Value {
    let mut stream = tokio::net::TcpStream::connect(node).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {node}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{response}");
    serde_json::from_str(body).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn serve_with_only_terminals_answers_health_and_the_session_commands() {
    let Some(tmux) = Server::start_in("ahjo-serve") else {
        return;
    };
    tmux.new_session("alpha", 100, 30);
    let node = serve(&tmux);
    let health = get(node.address, "/api/health").await;
    assert_eq!(health["status"], "ok", "{health}");
    listed(node.address, "alpha").await;

    let sent = ahjo(
        node.address,
        &["session", "send", "alpha", "echo cli-$((6*7))"],
    )
    .await;
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    eventually("the echo ran", || {
        capture(&tmux, "alpha")
            .lines()
            .any(|line| line.trim() == "cli-42")
            .then_some(())
    })
    .await;
    let listed = ahjo(node.address, &["session", "list", "--json"]).await;
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let sessions: Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert!(sessions.to_string().contains("\"alpha\""), "{sessions}");
    let verbs = ahjo(node.address, &["session"]).await;
    let verbs = String::from_utf8_lossy(&verbs.stdout);
    assert!(
        verbs.contains("ahjo session send <session> <text>"),
        "{verbs}"
    );
    let missing = ahjo(node.address, &["session", "send", "alpha"]).await;
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing <text>"));
    let unknown = ahjo(node.address, &["session", "read", "nobody-here"]).await;
    assert_eq!(unknown.status.code(), Some(1));
}

/// Linux only: the environment it reports is Linux or WSL.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn health_and_version_identify_the_serving_node() {
    let root = ahjo_testkit::fresh_dir("ahjo-health");
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[node]\ndevice = \"health-test\"\n[terminals]\nsocket = {:?}\n",
            root.join("tmux")
        ),
    )
    .unwrap();
    let mut command = std::process::Command::new(AHJO);
    command
        .args(["serve", "--config"])
        .arg(&config)
        .env("XDG_CONFIG_HOME", root.join("xdg"));
    let mut node = Node::start(&mut command, "127.0.0.1:0".parse().unwrap());
    let health = get(node.address, "/api/health").await;
    let version = get(node.address, "/api/version").await;
    assert_eq!(health["status"], "ok");
    assert_eq!(health["device"], "health-test");
    assert!(!health["node"].as_str().unwrap().is_empty());
    assert!(matches!(
        health["environment"].as_str(),
        Some("linux" | "wsl")
    ));
    assert_eq!(health["protocol"], ahjo_core::PROTOCOL);
    assert_eq!(health["version"], ahjo_node_kit::VERSION);
    assert!(ahjo_node_kit::VERSION.starts_with(env!("CARGO_PKG_VERSION")));
    assert_eq!(version["version"], health["version"]);
    assert!(
        health["timestamp"]
            .as_str()
            .unwrap()
            .parse::<jiff::Timestamp>()
            .is_ok()
    );
    node.stop();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn ahjo_mcp_relays_stdio_to_the_node() {
    let Some(tmux) = Server::start_in("ahjo-stdio") else {
        return;
    };
    tmux.new_session("alpha", 100, 30);
    let node = serve(&tmux);
    listed(node.address, "alpha").await;
    let mut child = tokio::process::Command::new(AHJO)
        .args([
            "mcp",
            "--area",
            "terminals",
            "--node",
            &node.address.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
    let messages = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-03-26", "capabilities": {},
                            "clientInfo": { "name": "test", "version": "1" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "session_list", "arguments": {} } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    ];
    for message in messages {
        stdin
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
    }
    let next = async |lines: &mut tokio::io::Lines<_>| -> Value {
        let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        serde_json::from_str(&line).unwrap()
    };
    let answer = next(&mut stdout).await;
    assert_eq!(answer["result"]["protocolVersion"], "2025-03-26");
    let answer = next(&mut stdout).await;
    assert_eq!(answer["id"], 2, "the notification got no answer line");
    let sessions: Value =
        serde_json::from_str(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(
        sessions["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "alpha"),
        "{sessions}"
    );
    // --area terminals: the sessions' tools, and no other area's.
    let answer = next(&mut stdout).await;
    let tools = answer["result"]["tools"].as_array().unwrap();
    assert!(!tools.is_empty());
    let terminals = ahjo::AREAS.iter().find(|a| a.name == "terminals").unwrap();
    assert!(
        tools
            .iter()
            .all(|t| terminals.commands.contains(&t["name"].as_str().unwrap())),
        "{answer}"
    );

    drop(stdin);
    let status = child.wait().await.unwrap();
    assert!(status.success(), "ends with stdin");
}

#[tokio::test(flavor = "multi_thread")]
async fn ahjo_mcp_answers_requests_when_the_node_is_down() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let mut child = tokio::process::Command::new(AHJO)
        .args(["mcp", "--node", &addr.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")
        .await
        .unwrap();
    drop(stdin);
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .await
        .unwrap();
    let answer: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(answer["id"], 7);
    assert!(
        answer["error"]["message"]
            .as_str()
            .unwrap()
            .contains("ahjo node at")
    );
}

/// A stand-in harness tmux knows by its own name (`claude`): it runs
/// `AGENT_RUN` as an agent runs a command, then idles.
const RUNNING_CLAUDE: &str = r#"
fn main() {
    if let Ok(run) = std::env::var("AGENT_RUN") {
        let _ = std::process::Command::new("sh").arg("-c").arg(run).status();
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}
"#;

/// A stand-in harness that says back each line it is sent, as `got: <line>`.
const ECHO_CLAUDE: &str = r#"
use std::io::{self, BufRead, Write};

fn main() {
    // Only what it got shows, each line once.
    let _ = std::process::Command::new("stty").arg("-echo").status();
    print!("\x1b[?2004h");
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        println!("got: {}", line.replace("\x1b[200~", "").replace("\x1b[201~", ""));
    }
}
"#;

/// `ahjo session send` run by an agent in a session puts the line naming
/// that session first in what reaches another agent; the same command
/// from a shell outside any session sends the text alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_from_an_agents_session_names_it_and_one_from_a_shell_does_not() {
    let Some(tmux) = Server::start_in("ahjo-from") else {
        return;
    };
    let dir = tmux.dir().canonicalize().unwrap();
    std::fs::create_dir_all(dir.join("echo")).unwrap();
    compile_program(&dir.join("echo/claude"), ECHO_CLAUDE);
    compile_program(&dir.join("claude"), RUNNING_CLAUDE);
    tmux.run(&[
        "new-session",
        "-d",
        "-s",
        "target",
        "-x",
        "120",
        "-y",
        "30",
        &dir.join("echo/claude").display().to_string(),
    ]);
    let node = serve(&tmux);
    listed(node.address, "target").await;
    // Claude Code's transcript of the lead's session says its model.
    let transcripts = dir.join("claude-config/projects/-work");
    std::fs::create_dir_all(&transcripts).unwrap();
    std::fs::write(
        transcripts.join("lead-1.jsonl"),
        "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus-5-5\"}}\n",
    )
    .unwrap();
    let done = dir.join("done");
    let run = format!(
        "{AHJO} session send target 'from-agent' --issue ahjo-c6l9 --node http://{} \
         > {out} 2>&1; echo $? > {done}",
        node.address,
        out = dir.join("out").display(),
        done = done.display()
    );
    tmux.run(&[
        "new-session",
        "-d",
        "-s",
        "lead",
        "-e",
        &format!("AGENT_RUN={run}"),
        "-e",
        "CLAUDE_EFFORT=low",
        "-e",
        &format!("CLAUDE_CONFIG_DIR={}", dir.join("claude-config").display()),
        "-e",
        "CLAUDE_CODE_SESSION_ID=lead-1",
        &dir.join("claude").display().to_string(),
    ]);
    let code = eventually("the agent's send ran", || {
        std::fs::read_to_string(&done)
            .ok()
            .filter(|c| c.ends_with('\n'))
    })
    .await;
    let out = std::fs::read_to_string(dir.join("out")).unwrap_or_default();
    assert_eq!(code.trim(), "0", "{out}");
    let id = tmux.display("=lead:", "#{session_id}");
    let from = format!("got: [from lead ({id}) · claude-code · Opus 5.5 · low · ahjo-c6l9]");
    eventually("the line and the text arrived", || {
        let screen = capture(&tmux, "target");
        (screen.contains(&from) && screen.lines().any(|l| l.trim() == "got: from-agent"))
            .then_some(())
    })
    .await;

    let sent = ahjo(node.address, &["session", "send", "target", "plain words"]).await;
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    eventually("the shell's send arrived", || {
        let screen = capture(&tmux, "target");
        screen
            .lines()
            .any(|l| l.trim() == "got: plain words")
            .then_some(screen)
    })
    .await;
    assert_eq!(
        capture(&tmux, "target").matches("[from ").count(),
        1,
        "the shell's send names no sender"
    );
}

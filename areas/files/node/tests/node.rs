use ahjo_node_kit::{NodeClient, cli};
use ahjo_testkit::node::Node;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn at(route: &str, path: &std::path::Path) -> String {
    format!("/api/files/{route}?path={}", enc(path.to_str().unwrap()))
}
async fn request(
    node: &Node,
    method: &str,
    uri: &str,
    body: impl Into<Body>,
    json: bool,
) -> (StatusCode, Vec<u8>) {
    let socket = tokio::net::TcpStream::connect(node.address())
        .await
        .unwrap();
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(socket))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", node.address().to_string());
    if json {
        req = req.header("content-type", "application/json");
    }
    let response = sender
        .send_request(req.body(body.into()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    (
        status,
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
}

#[tokio::test]
async fn node_routes_and_local_copy_stream() {
    let root = ahjo_testkit::fresh_dir("files-node");
    let conf = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &conf).await.unwrap();
    let roots = node.call("file_list", json!({})).await.unwrap();
    assert_eq!(roots["node"], node.id());
    let folder = root.join("folder");
    let dest = root.join("dest");
    let file = folder.join("note.txt");
    for dir in [&folder, &dest] {
        node.call("file_create_folder", json!({"path":dir}))
            .await
            .unwrap();
    }
    assert_eq!(
        request(&node, "POST", &at("file", &file), "hello", false)
            .await
            .0,
        StatusCode::CREATED
    );
    assert_eq!(
        request(&node, "GET", &at("file", &file), Body::empty(), false)
            .await
            .1,
        b"hello"
    );
    assert_eq!(
        request(&node, "PUT", &at("file", &file), "hello again", false)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    for (command, arguments) in [
        ("file_list", json!({"path": folder})),
        (
            "file_search_paths",
            json!({"under": folder, "query": "hello"}),
        ),
        ("file_search", json!({"path": folder, "query": "hello"})),
        ("file_diff", json!({"path": file})),
    ] {
        node.call(command, arguments).await.unwrap();
    }
    let copied = node
        .call("file_copy", json!({"path": file, "to": dest}))
        .await
        .unwrap();
    assert_eq!(copied["transfer"]["state"], "done", "{copied}");
    let shown = node
        .call("file_show_transfer", json!({"id": copied["id"]}))
        .await
        .unwrap();
    assert_eq!(shown["transfer"]["state"], "done", "{shown}");
    // The copy's old HTTP API is gone: file_copy and file_show_transfer are it.
    for (method, path) in [
        ("POST", "/api/files/bridge/start".to_string()),
        (
            "GET",
            format!("/api/files/bridge/events?id={}", "0".repeat(32)),
        ),
    ] {
        let (status, _) = request(&node, method, &path, Body::empty(), false).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    assert_eq!(
        std::fs::read(dest.join("note.txt")).unwrap(),
        b"hello again"
    );
    let moved = folder.join("renamed.txt");
    node.call("file_move", json!({"path": file, "to": moved}))
        .await
        .unwrap();
    node.call("file_delete", json!({"path": moved}))
        .await
        .unwrap();
    let (status, body) = request(&node, "POST", "/api/drops?name=note.txt", "drop", false).await;
    assert_eq!(status, StatusCode::CREATED);
    let drop: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        std::fs::read(drop["path"].as_str().unwrap()).unwrap(),
        b"drop"
    );
    let (status, body) = request(
        &node,
        "GET",
        "/api/files/file?node=elsewhere&path=%2F",
        Body::empty(),
        false,
    )
    .await;
    assert_eq!(status, StatusCode::MISDIRECTED_REQUEST);
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["error"]["code"], "unknown_node");
    let (status, body) = request(&node, "GET", "/api/files/file", Body::empty(), false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let error: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["error"]["code"], "bad_request");
    node.stop().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn exact_commands_are_exposed_to_mcp_and_cli_and_operate_on_files() {
    let root = ahjo_testkit::fresh_dir("files-commands");
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let client = NodeClient::new(Some(&node.url())).unwrap();
    let (answer, _) = client
        .request(
            Method::POST,
            "/mcp",
            Some(json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"ahjo/outputs":true}}})),
            None,
        )
        .await
        .unwrap();
    let mut actual = Vec::new();
    for tool in answer["result"]["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        if !name.starts_with("file_") {
            assert!(ahjo_node_kit::own::COMMANDS.contains(&name), "{name}");
            continue;
        }
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{name}");
        assert_eq!(tool["outputSchema"]["type"], "object", "{name}: {tool}");
        let error = node
            .call(name, json!({"unknown_input": "unused"}))
            .await
            .unwrap_err();
        assert_eq!(error.code, "invalid_argument", "{name}");
        assert!(error.message.contains("unknown_input"), "{name}: {error}");
        actual.push(name);
    }
    actual.sort();
    let mut expected = vec![
        "file_list",
        "file_read",
        "file_diff",
        "file_list_changes",
        "file_list_recent",
        "file_write",
        "file_create_folder",
        "file_move",
        "file_delete",
        "file_search_paths",
        "file_search",
        "file_copy",
        "file_resume",
        "file_show_transfer",
        "file_stat",
        "file_list_images",
        "file_read_image",
    ];
    expected.sort();
    assert_eq!(actual, expected);
    let mut out = Vec::new();
    let args = vec!["--node".into(), node.url()];
    cli::run("file", &args, &mut out).await.unwrap();
    let verbs = String::from_utf8(out).unwrap();
    assert_eq!(verbs.matches("ahjo file ").count(), 17, "{verbs}");
    for removed in ["find", "download", "upload"] {
        let error = cli::run(
            "file",
            &[removed.into(), "--node".into(), node.url()],
            &mut Vec::new(),
        )
        .await
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("no command file {removed}")),
            "{error}"
        );
    }
    for name in &expected {
        assert!(
            verbs.contains(&format!(
                "ahjo file {}",
                name.strip_prefix("file_").unwrap().replace('_', "-")
            )),
            "{name}: {verbs}"
        );
    }
    let file = root.join("note.txt");
    let dest = root.join("dest");
    std::fs::create_dir(&dest).unwrap();
    node.call("file_write", json!({"path":file,"text":"hello"}))
        .await
        .unwrap();
    let read = node.call("file_read", json!({"path":file})).await.unwrap();
    assert_eq!(read["text"], "hello");
    let absent = root.join("absent");
    let outside = root.parent().unwrap().join("outside-file-stat");
    let input = json!({"paths": [file, absent, outside]});
    let (stats, _) = client
        .request(
            Method::POST,
            "/api/call/file_stat",
            Some(input.clone()),
            None,
        )
        .await
        .unwrap();
    assert!(stats["times"][0].as_u64().is_some(), "{stats}");
    assert_eq!(stats["times"][1], Value::Null);
    assert_eq!(stats["times"][2], Value::Null);
    assert_eq!(node.call("file_stat", input).await.unwrap(), stats);
    let found = node
        .call("file_search_paths", json!({"under":root,"query":"note"}))
        .await
        .unwrap();
    assert_eq!(found["matches"][0]["name"], "note.txt");
    let copy = node
        .call("file_copy", json!({"path":file,"to":dest}))
        .await
        .unwrap();
    assert_eq!(copy["transfer"]["state"], "done");
    let err = node
        .call(
            "file_copy",
            json!({"path":file,"to":dest,"to_node":"elsewhere"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "unknown_node");
    node.stop().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn file_diff_command_matches_cli_and_prints_unified_lines() {
    let root = ahjo_testkit::fresh_dir("files-diff-command");
    let repo = root.join("repo");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let output = ahjo_testkit::git()
            .current_dir(&repo)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    let file = repo.join("note.txt");
    std::fs::write(&file, "before\n").unwrap();
    git(&["add", "note.txt"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-qm",
        "initial",
    ]);
    std::fs::write(&file, "after\n").unwrap();
    let plain = root.join("plain.txt");
    std::fs::write(&plain, "outside a repository").unwrap();
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let route = node.call("file_diff", json!({"path": file})).await.unwrap();
    let mut out = Vec::new();
    let args = vec![
        "diff".into(),
        file.to_string_lossy().into_owned(),
        "--node".into(),
        node.url(),
    ];
    assert_eq!(cli::run("file", &args, &mut out).await.unwrap(), 0);
    let text = String::from_utf8(out).unwrap();
    assert!(text.lines().any(|line| line == "-before"), "{text}");
    assert!(text.lines().any(|line| line == "+after"), "{text}");
    let mut args_json = args.clone();
    args_json.push("--json".into());
    let mut out = Vec::new();
    assert_eq!(cli::run("file", &args_json, &mut out).await.unwrap(), 0);
    assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), route);
    assert_eq!(
        node.call("file_diff", json!({"path": file})).await.unwrap(),
        route
    );
    // The HTTP command and the MCP command carry the same results.
    let client = NodeClient::new(Some(&node.url())).unwrap();
    for (command, args) in [
        ("file_diff", json!({"path": file, "whole": true})),
        ("file_list_changes", json!({"path": repo})),
    ] {
        let (routed, _) = client
            .request(
                Method::POST,
                &format!("/api/call/{command}"),
                Some(args.clone()),
                None,
            )
            .await
            .unwrap();
        assert_eq!(node.call(command, args).await.unwrap(), routed, "{command}");
    }
    let marks = node
        .call("file_list_changes", json!({"path": repo}))
        .await
        .unwrap();
    assert!(marks.to_string().contains("note.txt"), "{marks}");

    let (no_repo, _) = client
        .request(
            Method::POST,
            "/api/call/file_diff",
            Some(json!({"path":plain})),
            None,
        )
        .await
        .unwrap();
    assert_eq!(no_repo["repository"], "");
    assert_eq!(no_repo["diff"], "");
    assert_eq!(
        node.call("file_diff", json!({"path": plain}))
            .await
            .unwrap(),
        no_repo
    );
    let missing = root.join("missing");
    let error = client
        .request(
            Method::POST,
            "/api/call/file_diff",
            Some(json!({"path":missing})),
            None,
        )
        .await
        .unwrap_err();
    let error = error.downcast_ref::<ahjo_node_kit::NodeError>().unwrap();
    assert_eq!(error.status, StatusCode::NOT_FOUND);
    assert_eq!(
        node.call("file_diff", json!({"path": missing}))
            .await
            .unwrap_err()
            .code,
        error.code
    );
    node.stop().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_cli_browses_finds_edits_and_deletes() {
    async fn run(node: &Node, args: &[&str]) -> Value {
        let mut args: Vec<String> = args.iter().map(|s| (*s).into()).collect();
        args.extend(["--json".into(), "--node".into(), node.url()]);
        let mut out = Vec::new();
        assert_eq!(
            cli::run("file", &args, &mut out).await.unwrap(),
            0,
            "{args:?}"
        );
        serde_json::from_slice(&out).unwrap()
    }
    let root = ahjo_testkit::fresh_dir("files-cli-journey");
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let folder = root.join("folder");
    let file = folder.join("note.txt");
    let renamed = folder.join("renamed.txt");
    let root_text = root.to_str().unwrap();
    let folder_text = folder.to_str().unwrap();
    let file_text = file.to_str().unwrap();
    let renamed_text = renamed.to_str().unwrap();
    run(&node, &["create-folder", folder_text]).await;
    run(&node, &["write", file_text, "hello needle"]).await;
    assert_eq!(
        run(&node, &["read", file_text]).await["text"],
        "hello needle"
    );
    assert_eq!(
        run(&node, &["list", "--path", folder_text]).await["entries"][0]["name"],
        "note.txt"
    );
    assert_eq!(
        run(&node, &["search-paths", "note", "--under", root_text]).await["matches"][0]["name"],
        "note.txt"
    );
    assert_eq!(
        run(&node, &["search", root_text, "needle"]).await["matches"][0]["line"],
        1
    );
    let destination = root.join("copy-destination");
    run(&node, &["create-folder", destination.to_str().unwrap()]).await;
    let copied = run(&node, &["copy", file_text, destination.to_str().unwrap()]).await;
    assert_eq!(copied["transfer"]["state"], "done");
    assert_eq!(
        std::fs::read(destination.join("note.txt")).unwrap(),
        b"hello needle"
    );
    run(&node, &["move", file_text, renamed_text]).await;
    assert!(renamed.exists());
    run(&node, &["delete", renamed_text]).await;
    assert!(!renamed.exists());
    node.stop().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_cli_finds_recent_changes_and_names_and_round_trips_binary() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let root = ahjo_testkit::fresh_dir("files-cli-binary");
    let project = root.join("repo");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join("README.md"), "readme").unwrap();
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let mut out = Vec::new();
    assert_eq!(
        cli::run(
            "file",
            &[
                "list-recent".into(),
                "--json".into(),
                "--node".into(),
                node.url()
            ],
            &mut out
        )
        .await
        .unwrap(),
        0
    );
    let recent: Value = serde_json::from_slice(&out).unwrap();
    assert!(
        recent["files"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("repo/README.md"),
        "{recent}"
    );
    out.clear();
    assert_eq!(
        cli::run(
            "file",
            &[
                "search-paths".into(),
                "read".into(),
                "--json".into(),
                "--node".into(),
                node.url()
            ],
            &mut out
        )
        .await
        .unwrap(),
        0
    );
    let found: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(found["matches"][0]["name"], "README.md", "{found}");
    std::fs::write(root.join("read-outside.md"), "outside").unwrap();
    out.clear();
    assert_eq!(
        cli::run(
            "file",
            &[
                "search-paths".into(),
                "read".into(),
                "--under".into(),
                project.to_str().unwrap().into(),
                "--json".into(),
                "--node".into(),
                node.url(),
            ],
            &mut out,
        )
        .await
        .unwrap(),
        0
    );
    let found: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(found["matches"].as_array().unwrap().len(), 1, "{found}");
    assert_eq!(
        found["matches"][0]["path"],
        json!(project.join("README.md"))
    );
    out.clear();
    let dest = project.join("data.bin");
    let bytes = [0, 0xff, 0x80, 42];
    let data = STANDARD.encode(bytes);
    let args = vec![
        "write".into(),
        dest.to_string_lossy().into_owned(),
        data.clone(),
        "--base64".into(),
        "--node".into(),
        node.url(),
    ];
    out.clear();
    assert_eq!(cli::run("file", &args, &mut out).await.unwrap(), 0);
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    let replaced = [42, 0xfe, 0xff, 0];
    // The same bytes again are already there; others need --replace or --base.
    let again = node
        .call("file_write", json!({"path":dest,"text":data,"base64":true}))
        .await
        .unwrap();
    assert_eq!(again["unchanged"], true);
    assert_eq!(
        node.call(
            "file_write",
            json!({"path":dest,"text":STANDARD.encode(replaced),"base64":true})
        )
        .await
        .unwrap_err()
        .code,
        "base_required"
    );
    out.clear();
    assert_eq!(
        cli::run(
            "file",
            &[
                "write".into(),
                dest.to_str().unwrap().into(),
                STANDARD.encode(replaced),
                "--base64".into(),
                "--replace".into(),
                "--node".into(),
                node.url(),
            ],
            &mut out,
        )
        .await
        .unwrap(),
        0
    );
    assert_eq!(std::fs::read(&dest).unwrap(), replaced);
    out.clear();
    assert_eq!(
        cli::run(
            "file",
            &[
                "read".into(),
                dest.to_string_lossy().into_owned(),
                "--base64".into(),
                "--json".into(),
                "--node".into(),
                node.url()
            ],
            &mut out
        )
        .await
        .unwrap(),
        0
    );
    let read: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(
        STANDARD.decode(read["data"].as_str().unwrap()).unwrap(),
        replaced
    );
    let outside = root.parent().unwrap().join("outside-ahjo-file");
    assert_eq!(
        node.call(
            "file_write",
            json!({"path":outside,"text":data,"base64":true})
        )
        .await
        .unwrap_err()
        .code,
        "outside_roots"
    );
    node.stop().await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_work_as_the_files_view_does_under_the_roots() {
    let scratch = ahjo_testkit::fresh_dir("files-mcp");
    let folder = scratch.join("root");
    let other = scratch.join("other");
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir(&other).unwrap();
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(folder.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    std::fs::create_dir(folder.join("sub")).unwrap();
    std::fs::write(folder.join("notes.md"), "# Notes\nhello\n").unwrap();
    std::fs::write(folder.join("blob"), [0xff, 0xfe, 0x00]).unwrap();
    std::fs::write(other.join("secret"), "no").unwrap();

    let roots = node.call("file_list", json!({})).await.unwrap();
    assert_eq!(roots["roots"][0]["path"], json!(folder), "{roots}");

    let listing = node
        .call("file_list", json!({ "path": folder }))
        .await
        .unwrap();
    let names: Vec<&str> = listing["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["blob", "notes.md", "sub"], "{listing}");

    let notes = folder.join("notes.md");
    let read = node
        .call("file_read", json!({ "path": notes }))
        .await
        .unwrap();
    assert_eq!(read["text"], "# Notes\nhello\n");
    assert_eq!(read["truncated"], false);
    let version = read["version"].as_str().unwrap().to_owned();

    // A write from the version read lands; a second from the same stale
    // version is refused rather than overwriting the change.
    node.call(
        "file_write",
        json!({ "path": notes, "text": "edited\n", "base": version }),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "edited\n");
    let stale = node
        .call(
            "file_write",
            json!({ "path": notes, "text": "lost\n", "base": version }),
        )
        .await;
    assert_eq!(stale.unwrap_err().code, ahjo_files_contract::FILE_CHANGED);
    let client = NodeClient::new(Some(&node.url())).unwrap();
    for (verb, args, status, code) in [
        (
            "file_write",
            json!({"path": notes, "text": "lost\n", "base": version}),
            StatusCode::PRECONDITION_FAILED,
            ahjo_files_contract::FILE_CHANGED,
        ),
        (
            "file_list",
            json!({"path": notes}),
            StatusCode::BAD_REQUEST,
            ahjo_files_contract::NOT_FOLDER,
        ),
        (
            "file_read",
            json!({"path": other.join("secret")}),
            StatusCode::FORBIDDEN,
            ahjo_files_contract::OUTSIDE_ROOTS,
        ),
    ] {
        let error = client
            .request(Method::POST, &format!("/api/call/{verb}"), Some(args), None)
            .await
            .unwrap_err();
        let error = error.downcast_ref::<ahjo_node_kit::NodeError>().unwrap();
        assert_eq!((error.status, error.code.as_str()), (status, code));
    }
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "edited\n");
    let taken = node
        .call(
            "file_write",
            json!({ "path": notes, "text": "x", "new": true }),
        )
        .await;
    assert!(taken.unwrap_err().message.contains("already"));

    node.call("file_create_folder", json!({ "path": folder.join("made") }))
        .await
        .unwrap();
    node.call(
        "file_move",
        json!({ "path": notes, "to": folder.join("made/notes.md") }),
    )
    .await
    .unwrap();
    assert!(!notes.exists() && folder.join("made/notes.md").exists());

    let found = node
        .call(
            "file_search_paths",
            json!({ "under": folder, "query": "NOTES" }),
        )
        .await
        .unwrap();
    assert_eq!(found["matches"][0]["name"], "notes.md", "{found}");
    let lines = node
        .call("file_search", json!({ "path": folder, "query": "edited" }))
        .await
        .unwrap();
    assert_eq!(lines["matches"][0]["line"], 1, "{lines}");

    node.call("file_delete", json!({ "path": folder.join("made") }))
        .await
        .unwrap();
    assert!(!folder.join("made").exists());

    // The Files view's one rule: outside the roots is refused.
    let outside = node
        .call("file_read", json!({ "path": other.join("secret") }))
        .await;
    assert!(outside.unwrap_err().message.contains("Outside"));
    let binary = node
        .call("file_read", json!({ "path": folder.join("blob") }))
        .await;
    assert!(binary.unwrap_err().message.contains("is not text"));

    // Copy to another folder on this node, through the bridge.
    std::fs::create_dir_all(folder.join("into")).unwrap();
    std::fs::write(folder.join("carried.txt"), "carried").unwrap();
    let copied = node
        .call(
            "file_copy",
            json!({ "path": folder.join("carried.txt"), "to": folder.join("into") }),
        )
        .await
        .unwrap();
    assert_eq!(copied["transfer"]["state"], "done", "{copied}");
    let carried = std::fs::read_to_string(folder.join("into/carried.txt")).unwrap();
    assert_eq!(carried, "carried");
    let followed = node
        .call("file_show_transfer", json!({ "id": copied["id"] }))
        .await
        .unwrap();
    assert_eq!(followed["transfer"]["state"], "done");
    let again = node
        .call(
            "file_copy",
            json!({ "path": folder.join("carried.txt"), "to": folder.join("into") }),
        )
        .await;
    let refused = again.unwrap_err().message;
    assert!(
        refused.contains("file resume"),
        "never over an existing name: {refused}"
    );
    // Once the name is free, the failed copy resumes by its id alone.
    let id = refused.split("file resume ").nth(1).unwrap();
    let id = id.split_whitespace().next().unwrap().to_owned();
    std::fs::remove_file(folder.join("into/carried.txt")).unwrap();
    let resumed = node.call("file_resume", json!({ "id": id })).await.unwrap();
    assert_eq!(resumed["transfer"]["state"], "done", "{resumed}");
    assert_eq!(
        std::fs::read_to_string(folder.join("into/carried.txt")).unwrap(),
        "carried"
    );
    let unknown = node
        .call("file_resume", json!({ "id": "0".repeat(32) }))
        .await;
    assert!(unknown.unwrap_err().message.contains("no transfer"));
    let nowhere = node
        .call(
            "file_copy",
            json!({ "path": folder.join("carried.txt"), "to": folder, "to_node": "elsewhere" }),
        )
        .await;
    assert_eq!(nowhere.unwrap_err().code, "unknown_node");
    node.stop().await;
    std::fs::remove_dir_all(scratch).unwrap();
}

/// A PNG's signature and header, saying it is `width` by `height`.
/// A path Claude Code printed from its scratchpad, under the temporary
/// folder it keeps for the user: outside every root, so refused, until the
/// config names that folder as scratch. Then the file and the picture open
/// by their paths, as a click on them in a session asks, though the folder
/// is no root, is in no find, and was not there when the node started.
#[tokio::test(flavor = "multi_thread")]
async fn a_scratch_folder_is_served_by_path_and_is_no_root() {
    let dir = ahjo_testkit::fresh_dir("files-scratch");
    let root = dir.join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("kept.txt"), "kept").unwrap();
    let claude = dir.join("claude-1000");
    let project = claude.join("-srv-totem/58cbe4a9-7000-4251-9c24-a5cfdba281c9/scratchpad/attach");
    let session = claude.join("s/879789276370/scratchpad/design-arms/c");
    let fill = || {
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(project.join("attach-480-swarm.png"), png(480, 320)).unwrap();
        std::fs::write(session.join("shot.png"), png(640, 480)).unwrap();
        std::fs::write(session.join("notes-scratchword.md"), "# Arms\n").unwrap();
    };
    let quoted = |path: &std::path::Path| serde_json::to_string(path.to_str().unwrap()).unwrap();
    let notes = session.join("notes-scratchword.md");
    let shot = session.join("shot.png");

    // As Perttu's node stood: the roots alone.
    fill();
    let config = format!("[files]\nroots = [{}]\n", quoted(&root));
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let refused = node
        .call("file_read", json!({"path": notes}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "outside_roots");
    let (status, _) = request(&node, "GET", &at("file", &shot), Body::empty(), false).await;
    assert_ne!(status, StatusCode::OK);
    node.stop().await;
    std::fs::remove_dir_all(&claude).unwrap();

    // The folder named as scratch, and not there yet: the node starts.
    let config = format!(
        "[files]\nroots = [{}]\nscratch = [{}]\n",
        quoted(&root),
        quoted(&claude)
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let absent = node
        .call("file_read", json!({"path": notes}))
        .await
        .unwrap_err();
    assert_eq!(absent.code, "not_found");
    fill();

    let read = node
        .call("file_read", json!({"path": notes}))
        .await
        .unwrap();
    assert_eq!(read["text"], "# Arms\n", "{read}");
    // The bytes the app's reader and picture view ask for.
    for picture in [&shot, &project.join("attach-480-swarm.png")] {
        let (status, body) =
            request(&node, "GET", &at("file", picture), Body::empty(), false).await;
        assert_eq!(status, StatusCode::OK, "{}", picture.display());
        assert_eq!(body, std::fs::read(picture).unwrap());
    }
    let image = node
        .call(
            "file_read_image",
            json!({"folder": session, "path": "shot.png"}),
        )
        .await
        .unwrap();
    assert_eq!(image["width"], 640, "{image}");
    let listing = node
        .call("file_list", json!({"path": session}))
        .await
        .unwrap();
    assert_eq!(listing["entries"].as_array().unwrap().len(), 2, "{listing}");
    let stat = node
        .call(
            "file_stat",
            json!({"paths": [shot, session.join("absent.png")]}),
        )
        .await
        .unwrap();
    assert!(
        stat["times"][0].is_number() && stat["times"][1].is_null(),
        "{stat}"
    );

    // No root: not listed, and no find across the roots walks it.
    let roots = node.call("file_list", json!({})).await.unwrap();
    assert_eq!(roots["roots"].as_array().unwrap().len(), 1, "{roots}");
    let found = node
        .call("file_search_paths", json!({"query": "scratchword"}))
        .await
        .unwrap();
    assert_eq!(found["matches"], json!([]), "{found}");
    // The folder itself is not to be removed or renamed, as a root is not.
    let whole = node
        .call("file_delete", json!({"path": claude}))
        .await
        .unwrap_err();
    assert_ne!(whole.code, "not_found", "{whole}");
    assert!(claude.is_dir());
    // Its neighbour is still outside.
    std::fs::write(dir.join("private.txt"), "no").unwrap();
    let outside = node
        .call("file_read", json!({"path": dir.join("private.txt")}))
        .await
        .unwrap_err();
    assert_eq!(outside.code, "outside_roots");

    // A link standing where the folder was is not the folder: what it
    // leads to is not served.
    #[cfg(unix)]
    {
        let elsewhere = dir.join("elsewhere");
        std::fs::rename(&claude, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &claude).unwrap();
        let linked = node
            .call("file_read", json!({"path": notes}))
            .await
            .unwrap_err();
        assert_eq!(linked.code, "outside_roots");
    }
    node.stop().await;
    std::fs::remove_dir_all(dir).unwrap();
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend(b"\x08\x02\0\0\0");
    bytes
}

/// An assistant finds the screenshots an agent left in a folder and sees
/// one as an image; nothing outside the folder is reached, by a climb or
/// a link, and what is not a small PNG, JPEG or WebP is refused by name.
#[tokio::test(flavor = "multi_thread")]
async fn images_in_a_folder_are_listed_and_given_as_image_content() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let scratch = ahjo_testkit::fresh_dir("files-images");
    let root = scratch.join("root");
    let shots = root.join("project/shots");
    std::fs::create_dir_all(shots.join("run-2")).unwrap();
    std::fs::create_dir_all(shots.join(".cache")).unwrap();
    let old = std::fs::File::create(shots.join("old.jpg")).unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    drop(old);
    let picture = png(640, 480);
    std::fs::write(shots.join("run-2/home.png"), &picture).unwrap();
    std::fs::write(shots.join(".cache/hidden.png"), png(1, 1)).unwrap();
    std::fs::write(shots.join("notes.txt"), "not an image").unwrap();
    std::fs::write(shots.join("fake.png"), "<svg/>").unwrap();
    std::fs::write(shots.join("huge.png"), png(9000, 10)).unwrap();
    let big = std::fs::File::create(shots.join("big.webp")).unwrap();
    big.set_len(6 << 20).unwrap();
    drop(big);
    // Outside the folder: a sibling under the root, and outside every root.
    std::fs::write(root.join("project/secret.png"), png(2, 2)).unwrap();
    std::fs::write(scratch.join("private.png"), png(3, 3)).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("project/secret.png"), shots.join("sibling.png"))
            .unwrap();
        std::os::unix::fs::symlink(scratch.join("private.png"), shots.join("private.png")).unwrap();
    }
    let config = format!(
        "[files]\nroots = [{}]\n",
        serde_json::to_string(root.to_str().unwrap()).unwrap()
    );
    let node = Node::start(&[ahjo_files::LISTING], &config).await.unwrap();
    let folder = shots.to_str().unwrap();

    let listed = node
        .call("file_list_images", json!({"folder": folder}))
        .await
        .unwrap();
    let paths: Vec<&str> = listed["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|image| image["path"].as_str().unwrap())
        .collect();
    let mut newest = paths[..paths.len() - 1].to_vec();
    newest.sort_unstable();
    assert_eq!(
        newest,
        ["big.webp", "fake.png", "huge.png", "run-2/home.png"]
    );
    assert_eq!(paths.last(), Some(&"old.jpg"), "oldest last: {listed}");
    let big = listed["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|image| image["path"] == "big.webp")
        .unwrap();
    assert_eq!(big["too_large"], true);
    assert_eq!(big["mime_type"], "image/webp");
    let one = node
        .call("file_list_images", json!({"folder": folder, "limit": 1}))
        .await
        .unwrap();
    assert_eq!(one["images"].as_array().unwrap().len(), 1);
    assert_eq!(one["truncated"], true);

    // The image itself, as MCP image content after its metadata.
    let client = NodeClient::new(Some(&node.url())).unwrap();
    let call = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "file_read_image", "arguments": { "folder": folder, "path": "run-2/home.png" } },
    });
    let (answer, _) = client
        .request(Method::POST, "/mcp/files", Some(call), None)
        .await
        .unwrap();
    let result = &answer["result"];
    assert_eq!(result["isError"], false, "{answer}");
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    assert_eq!(
        STANDARD
            .decode(content[1]["data"].as_str().unwrap())
            .unwrap(),
        picture
    );
    let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["image"], Value::Null, "the bytes not in the text");
    // The structured result is the text with the image: ChatGPT reads only it.
    let mut structured = result["structuredContent"].clone();
    let image = structured.as_object_mut().unwrap().remove("image").unwrap();
    assert_eq!(text, structured);
    assert_eq!(image["data"], content[1]["data"]);
    assert_eq!(image["mime_type"], "image/png");
    assert_eq!(
        (text["width"].clone(), text["height"].clone()),
        (json!(640), json!(480))
    );
    assert_eq!(text["path"], "run-2/home.png");

    // Refused, each by what is wrong.
    let refused = async |folder: &std::path::Path, path: &str| {
        node.call("file_read_image", json!({"folder": folder, "path": path}))
            .await
            .unwrap_err()
            .code
    };
    assert_eq!(refused(&shots, "../secret.png").await, "outside_roots");
    let climb = node
        .call(
            "file_read_image",
            json!({"folder": folder, "path": "../secret.png"}),
        )
        .await
        .unwrap_err();
    assert!(climb.message.contains("leads out of"), "{climb}");
    // A leading slash is still a path from the folder.
    assert_eq!(refused(&shots, "/etc/hostname").await, "not_found");
    #[cfg(unix)]
    {
        assert_eq!(refused(&shots, "sibling.png").await, "outside_roots");
        assert_eq!(refused(&shots, "private.png").await, "outside_roots");
    }
    assert_eq!(refused(&scratch, "private.png").await, "outside_roots");
    assert_eq!(refused(&shots, "fake.png").await, "not_image");
    assert_eq!(refused(&shots, "notes.txt").await, "not_image");
    assert_eq!(refused(&shots, "big.webp").await, "too_large");
    assert_eq!(refused(&shots, "huge.png").await, "too_large");
    assert_eq!(refused(&shots, "absent.png").await, "not_found");
    let error = node
        .call("file_list_images", json!({"folder": scratch}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "outside_roots");

    // The command line: plain output names the image, --json gives it.
    let args = |json: bool| {
        let mut args: Vec<String> = vec![
            "read-image".into(),
            "--folder".into(),
            folder.into(),
            "--path".into(),
            "run-2/home.png".into(),
            "--node".into(),
            node.url(),
        ];
        if json {
            args.push("--json".into());
        }
        args
    };
    let mut out = Vec::new();
    assert_eq!(cli::run("file", &args(true), &mut out).await.unwrap(), 0);
    let printed: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(printed["image"]["mime_type"], "image/png");
    assert_eq!(
        STANDARD
            .decode(printed["image"]["data"].as_str().unwrap())
            .unwrap(),
        picture
    );
    let mut out = Vec::new();
    assert_eq!(cli::run("file", &args(false), &mut out).await.unwrap(), 0);
    let printed = String::from_utf8(out).unwrap();
    assert!(printed.contains("given with --json"), "{printed}");
    assert!(printed.contains("640"), "{printed}");
    node.stop().await;
    std::fs::remove_dir_all(scratch).unwrap();
}

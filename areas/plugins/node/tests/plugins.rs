//! The plugins area on a node of its own (ADR 0007): what `[plugins]`
//! names, and `plugin_open` reaching the app through view control, with a
//! socket client standing in for the app.

use ahjo_testkit::node::Node;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

const TOTEM: &str = "[plugins.totem]\npage = \"http://127.0.0.1:8417/\"\n";

#[tokio::test(flavor = "multi_thread")]
async fn plugin_list_says_what_the_config_names() {
    let node = Node::start(&[ahjo_plugins::LISTING], TOTEM).await.unwrap();
    assert_eq!(
        node.call("plugin_list", json!({})).await,
        Ok(json!({ "plugins": [{ "name": "totem", "page": "http://127.0.0.1:8417/" }] }))
    );
    node.stop().await;

    let none = Node::start(&[ahjo_plugins::LISTING], "").await.unwrap();
    assert_eq!(
        none.call("plugin_list", json!({})).await,
        Ok(json!({ "plugins": [] }))
    );
    assert_eq!(
        none.call("plugin_open", json!({ "name": "totem" }))
            .await
            .unwrap_err()
            .code,
        "no_plugins"
    );
    none.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_the_node_cannot_use_stops_it() {
    for config in [
        "[plugins.totem]\n",
        "[plugins.totem]\npage = \"127.0.0.1:8417\"\n",
        "[plugins.totem]\npage = \"http://a/\"\nstart = \"totem.exe\"\n",
    ] {
        let refused = match Node::start(&[ahjo_plugins::LISTING], config).await {
            Ok(_) => panic!("started with {config:?}"),
            Err(error) => format!("{error:#}"),
        };
        assert!(refused.contains("plugins"), "{config:?}: {refused}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn plugin_open_shows_it_in_the_app_through_view_control() {
    let node = Node::start(&[ahjo_plugins::LISTING], TOTEM).await.unwrap();
    assert_eq!(
        node.call("plugin_open", json!({ "name": "Totem" }))
            .await
            .unwrap_err()
            .code,
        "no_app"
    );
    let unknown = node
        .call("plugin_open", json!({ "name": "gallery" }))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, "unknown_plugin");
    assert!(unknown.message.contains("totem"), "{}", unknown.message);

    let (mut app, _) = tokio_tungstenite::connect_async(node.ws()).await.unwrap();
    app.next().await.unwrap().unwrap(); // the hello
    app.send(Message::Binary(
        [&[0xb0][..], br#"{"page":"sessions"}"#].concat().into(),
    ))
    .await
    .unwrap();
    while node.call("view_show", json!({})).await.unwrap()["apps"] == json!([]) {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let app_answers = async {
        let told = app.next().await.unwrap().unwrap().into_data();
        assert_eq!(told[0], 0xb8);
        let command: Value = serde_json::from_slice(&told[5..]).unwrap();
        assert_eq!(
            command,
            json!({ "do": "open", "page": "plugins", "plugin": "totem", "node": node.id() })
        );
        let answer = br#"{"ok":true,"view":{"page":"sessions"}}"#;
        app.send(Message::Binary(
            [&[0xb1][..], &told[1..5], answer].concat().into(),
        ))
        .await
        .unwrap();
    };
    let (opened, ()) = tokio::join!(
        node.call("plugin_open", json!({ "name": "Totem" })),
        app_answers
    );
    assert_eq!(
        opened,
        Ok(json!({
            "plugin": { "name": "totem", "page": "http://127.0.0.1:8417/" },
            "page": "sessions",
        }))
    );
    drop(app);
    node.stop().await;
}

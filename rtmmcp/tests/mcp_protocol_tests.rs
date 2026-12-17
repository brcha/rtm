//! The server over the MCP protocol, through rmcp's client on an in-memory pipe.

use std::path::PathBuf;
use std::sync::Arc;

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ContentBlock};
use rtmmcp::{Source, Sources};
use serde_json::{Value, json};

fn scratch_file() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rtmmcp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("todo.txt");
    std::fs::write(&file, "Buy milk\n").unwrap();
    file
}

fn object(value: Value) -> serde_json::Map<String, Value> {
    value.as_object().unwrap().clone()
}

/// Calls tool `name` with `arguments` and returns its text, which must not be an error.
async fn call(
    client: &rmcp::service::RunningService<rmcp::RoleClient, ()>,
    name: &'static str,
    arguments: Value,
) -> String {
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(object(arguments)))
        .await
        .unwrap();
    assert_ne!(result.is_error, Some(true), "{result:?}");
    let ContentBlock::Text(text) = &result.content[0] else {
        panic!("not text: {:?}", result.content);
    };
    text.text.clone()
}

#[tokio::test]
async fn test_initialize_list_and_call_a_tool() {
    let file = scratch_file();
    let sources: Sources = {
        let file = file.clone();
        Arc::new(move || {
            Ok(vec![Source {
                path: file.clone(),
                name: Some("home".to_owned()),
                sync: false,
                vcs: None,
            }])
        })
    };
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(server_io);
    let server = tokio::spawn(rtmmcp::serve_on(sources, read, write));
    let client = ().serve(client_io).await.unwrap();

    let info = client.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "rtm");
    let tools = client.list_all_tools().await.unwrap();
    let list_files = tools.iter().find(|tool| tool.name == "list_files").unwrap();
    assert_eq!(
        list_files.annotations.as_ref().unwrap().read_only_hint,
        Some(true)
    );

    let result = client
        .call_tool(CallToolRequestParams::new("list_files"))
        .await
        .unwrap();
    assert_ne!(result.is_error, Some(true));
    let ContentBlock::Text(text) = &result.content[0] else {
        panic!("not text: {:?}", result.content);
    };
    assert_eq!(
        text.text,
        format!("home: {} (not synced, default)", file.display())
    );

    let hints = |name: &str| {
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        tool.annotations.as_ref().unwrap().destructive_hint
    };
    assert_eq!(hints("add_item"), Some(false));
    assert_eq!(hints("edit_item"), Some(false));
    assert_eq!(hints("delete_item"), Some(true));
    assert_eq!(hints("archive_items"), Some(false));

    let added = call(
        &client,
        "add_item",
        json!({"line": "2026-01-01 Pay rent +home"}),
    )
    .await;
    assert_eq!(added, "Added 2 2026-01-01 Pay rent +home");
    let listed = call(&client, "list_items", json!({"projects": ["home"]})).await;
    assert_eq!(listed, "2 2026-01-01 Pay rent +home");
    let refused = client
        .call_tool(
            CallToolRequestParams::new("delete_item")
                .with_arguments(object(json!({"number": 2, "text": "Pay the rent"}))),
        )
        .await
        .unwrap();
    assert_eq!(refused.is_error, Some(true));
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 2);
    let both = client
        .call_tool(
            CallToolRequestParams::new("archive_items").with_arguments(object(
                json!({"older_than_days": 7, "completed_before": "2026-10-01"}),
            )),
        )
        .await
        .unwrap();
    assert_eq!(both.is_error, Some(true));

    let add = tools.iter().find(|tool| tool.name == "add_item").unwrap();
    let schema = Value::Object(add.input_schema.as_ref().clone());
    assert!(!schema.to_string().contains("$ref"), "{schema}");
    let parent = &schema["properties"]["parent"];
    assert!(parent["type"].to_string().contains("object"), "{parent}");
    assert!(parent["properties"]["number"].is_object() && parent["properties"]["text"].is_object());
    assert!(
        !schema["required"].to_string().contains("parent"),
        "{schema}"
    );

    let line = "2026-01-01 Pay rent +home";
    let sub = call(
        &client,
        "add_item",
        json!({"line": "Send the cheque", "parent": {"number": 2, "text": line}}),
    )
    .await;
    let lines: Vec<String> = std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(sub, format!("Added 3 {}\nParent: 2 {}", lines[2], lines[1]));
    assert!(
        lines[1].contains(" uuid:") && lines[2].contains(" sub:"),
        "{lines:?}"
    );

    assert_eq!(hints("move_item"), Some(false));
    let moving = tools.iter().find(|tool| tool.name == "move_item").unwrap();
    let schema = Value::Object(moving.input_schema.as_ref().clone());
    assert!(!schema.to_string().contains("$ref"), "{schema}");
    let parent = &schema["properties"]["parent"];
    assert!(parent["type"].to_string().contains("object"), "{parent}");
    assert!(parent["properties"]["number"].is_object() && parent["properties"]["text"].is_object());
    let required = schema["required"].to_string();
    assert!(
        !required.contains("parent") && !required.contains("top_level"),
        "{schema}"
    );

    let milk = "Buy milk";
    let moved = call(
        &client,
        "move_item",
        json!({"number": 1, "text": milk, "parent": {"number": 2, "text": lines[1]}}),
    )
    .await;
    let after: Vec<String> = std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        after[0],
        format!("{milk} sub:{}", lines[1].rsplit("uuid:").next().unwrap())
    );
    assert_eq!(
        moved,
        format!("Moved 1 {}\nParent: 2 {}", after[0], after[1])
    );
    let top = call(
        &client,
        "move_item",
        json!({"number": 1, "text": after[0], "top_level": true}),
    )
    .await;
    assert_eq!(top, format!("Moved 1 {milk}\nIt is now a top-level item."));
    let before = std::fs::read_to_string(&file).unwrap();
    for arguments in [
        json!({"number": 1, "text": milk}),
        json!({"number": 1, "text": milk, "top_level": true,
               "parent": {"number": 2, "text": after[1]}}),
    ] {
        let refused = client
            .call_tool(CallToolRequestParams::new("move_item").with_arguments(object(arguments)))
            .await
            .unwrap();
        assert_eq!(refused.is_error, Some(true));
        let ContentBlock::Text(text) = &refused.content[0] else {
            panic!("not text: {:?}", refused.content);
        };
        assert!(text.text.ends_with("Nothing was changed."), "{}", text.text);
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);

    let before = std::fs::read_to_string(&file).unwrap();
    let missing = client
        .call_tool(
            CallToolRequestParams::new("add_item")
                .with_arguments(object(json!({"line": "Another", "parent": {"number": 2}}))),
        )
        .await
        .unwrap();
    assert_eq!(missing.is_error, Some(true));
    let ContentBlock::Text(text) = &missing.content[0] else {
        panic!("not text: {:?}", missing.content);
    };
    assert!(
        text.text.contains("text") && !text.text.ends_with("Nothing was changed."),
        "{}",
        text.text
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);

    client.cancel().await.unwrap();
    server.await.unwrap().unwrap();
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

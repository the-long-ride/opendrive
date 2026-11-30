use super::{server::ExplorerServer, transport::serve_http, SessionGrant};
use crate::runtime::bridge::Bridge;
use opendrive_core::Settings;
use rmcp::ServiceExt;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[path = "http_session_tests.rs"]
mod http_session_tests;
#[path = "startup_tests.rs"]
mod startup_tests;

fn server() -> ExplorerServer {
    let (bridge, _) = Bridge::new(Settings::default());
    ExplorerServer::new(bridge, SessionGrant::new(None, false).unwrap())
}

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}
    }})
}

#[test]
fn bound_grant_rejects_changes_to_the_running_account_identity() {
    let (bridge, _) = Bridge::new(Settings::default());
    let email = "original@example.test";
    let account = bridge
        .add_account("Original".into(), email.into(), "Original".into(), false)
        .unwrap()
        .accounts[0]
        .id;
    bridge.set_mcp_writes(account, true).unwrap();
    let grant = SessionGrant::new(Some(account), true)
        .unwrap()
        .bind(&bridge)
        .unwrap();
    assert_eq!(grant.authorize(&bridge, account, true), Ok(()));

    let controller = bridge.controller_handle();
    controller
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(account)
        .unwrap()
        .email = "replacement@example.test".into();
    let changed = Err("Account changed or disabled; restart this MCP session");
    assert_eq!(grant.authorize(&bridge, account, false), changed);
    {
        let mut controller = controller.lock().unwrap();
        let item = controller.accounts.get_account_mut(account).unwrap();
        item.email = email.into();
        item.credential_set_id = uuid::Uuid::new_v4();
    }
    assert_eq!(grant.authorize(&bridge, account, true), changed);
}

#[tokio::test]
async fn stdio_negotiates_protocol_and_advertises_tools_for_each_grant() {
    let (bridge, _) = Bridge::new(Settings::default());
    let account = bridge
        .add_account(
            "Fixture".into(),
            "fixture@example.test".into(),
            "Fixture".into(),
            false,
        )
        .unwrap()
        .accounts[0]
        .id;
    let reads = [
        "diagnostics",
        "list_folder",
        "list_favorites",
        "list_trash",
        "resolve_favorite",
    ];
    let reader = ExplorerServer::new(
        bridge.clone(),
        SessionGrant::new(Some(account), false).unwrap(),
    );
    stdio_tools(reader, &reads, "This MCP session is read-only").await;

    bridge.set_mcp_writes(account, true).unwrap();
    let writer = ExplorerServer::new(bridge, SessionGrant::new(Some(account), true).unwrap());
    let writes = [
        "sync_down",
        "sync_up",
        "sync_clear",
        "rename",
        "copy",
        "move",
    ];
    let tools: Vec<_> = reads.into_iter().chain(writes).collect();
    stdio_tools(writer, &tools, "A node is required").await;
}

async fn stdio_tools(drive: ExplorerServer, expected_names: &[&str], rename_error: &str) {
    let (client, transport) = tokio::io::duplex(16 * 1024);
    let (reader, writer) = tokio::io::split(transport);
    let running = tokio::spawn(async move {
        drive
            .serve((reader, writer))
            .await
            .unwrap()
            .waiting()
            .await
            .unwrap()
    });
    let (input, mut output) = tokio::io::split(client);
    let mut input = BufReader::new(input).lines();
    output
        .write_all(format!("{}\n", initialize()).as_bytes())
        .await
        .unwrap();
    let line = tokio::time::timeout(std::time::Duration::from_secs(2), input.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["result"]["serverInfo"]["name"], "opendrive");
    output
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .unwrap();
    output
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n")
        .await
        .unwrap();
    let line = tokio::time::timeout(std::time::Duration::from_secs(2), input.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let response: Value = serde_json::from_str(&line).unwrap();
    let names: Vec<_> = response["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, expected_names);
    for (id, tool, args, expected_error) in [
        (3, "diagnostics", json!({}), None),
        (4, "rename", json!({}), Some(rename_error)),
        (5, "share", json!({}), Some("Unknown OpenDrive MCP tool")),
        (
            6,
            "diagnostics",
            json!({"node":1}),
            Some("Unexpected tool arguments"),
        ),
        (
            7,
            "list_folder",
            json!({"folder":"not-a-node"}),
            Some("Invalid tool arguments"),
        ),
    ] {
        let request = json!({
            "jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":tool,"arguments":args}
        });
        output
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        let line = tokio::time::timeout(std::time::Duration::from_secs(2), input.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let result: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(result["id"], id);
        if let Some(error) = expected_error {
            assert_eq!(result["result"]["isError"], true);
            assert_eq!(result["result"]["structuredContent"]["error"], error);
        } else {
            assert_eq!(
                result["result"]["structuredContent"]["sync"]["queue_depth"],
                0
            );
        }
    }
    drop(output);
    running.abort();
}

#[tokio::test]
async fn loopback_http_requires_token_and_rejects_foreign_origins_and_hosts() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let token = "32-test-credential-abcdef0123456789";
    let job = tokio::spawn(serve_http(listener, server(), token.into(), None));
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap();
    let url = format!("http://{addr}/mcp");
    let post = || {
        http.post(&url)
            .json(&initialize())
            .header("Accept", "application/json, text/event-stream")
    };
    assert_eq!(post().send().await.unwrap().status(), 401);
    assert_eq!(
        post().bearer_auth("wrong").send().await.unwrap().status(),
        401
    );
    assert_eq!(
        post()
            .bearer_auth(token)
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        post()
            .bearer_auth(token)
            .header("Origin", "https://example.test")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        post()
            .bearer_auth(token)
            .header("Host", "external.test")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let response = post()
        .bearer_auth(token)
        .header("Origin", format!("http://{addr}"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(response.text().await.unwrap().contains("opendrive"));
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
}

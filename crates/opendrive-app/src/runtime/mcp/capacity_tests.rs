use super::{Bridge, ExplorerServer, SessionGrant};
use opendrive_core::Settings;
use rmcp::ServiceExt;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};

async fn send(mut writer: impl AsyncWrite + Unpin, message: Value) {
    writer
        .write_all(format!("{message}\n").as_bytes())
        .await
        .unwrap();
}

async fn receive(reader: &mut Lines<impl AsyncBufRead + Unpin>) -> Value {
    let frame = tokio::time::timeout(Duration::from_secs(5), reader.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_str(&frame).unwrap()
}

#[tokio::test]
async fn a_busy_server_rejects_new_work_and_recovers_when_the_permit_returns() {
    let (bridge, _) = Bridge::new(Settings::default());
    let server = ExplorerServer::new(bridge, SessionGrant::new(None, false).unwrap());
    let busy = Arc::clone(&server.operations).try_acquire_owned().unwrap();
    let (client, transport) = tokio::io::duplex(16 * 1024);
    let worker = tokio::spawn(async move {
        server
            .serve(tokio::io::split(transport))
            .await
            .unwrap()
            .waiting()
            .await
    });
    let (input, mut output) = tokio::io::split(client);
    let mut input = BufReader::new(input).lines();
    send(&mut output, json!({
        "jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}
        }
    })).await;
    assert_eq!(
        receive(&mut input).await["result"]["serverInfo"]["name"],
        "opendrive"
    );
    send(
        &mut output,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    let diagnostics = |id| {
        json!({
            "jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"diagnostics"}
        })
    };
    send(&mut output, diagnostics(2)).await;
    let denied = receive(&mut input).await;
    assert_eq!(denied["id"], 2);
    assert_eq!(denied["result"]["isError"], true);
    assert_eq!(
        denied["result"]["structuredContent"]["error"],
        "OpenDrive is busy with another MCP operation"
    );

    drop(busy);
    send(&mut output, diagnostics(3)).await;
    let resumed = receive(&mut input).await;
    assert_eq!(resumed["id"], 3);
    assert_eq!(
        resumed["result"]["structuredContent"]["sync"]["queue_depth"],
        0
    );
    worker.abort();
}

use super::{initialize, serve_http, server, Bridge, ExplorerServer, SessionGrant, Settings};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::task::JoinHandle;
use uuid::Uuid;

const TOKEN: &str = "local-integration-token-0123456789";
const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";

struct Gateway {
    client: Client,
    url: String,
    worker: JoinHandle<anyhow::Result<()>>,
}

struct Session {
    id: String,
    protocol: String,
}

impl Gateway {
    fn start(server: ExplorerServer) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        Self {
            client: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(8))
                .build()
                .unwrap(),
            url,
            worker: tokio::spawn(serve_http(listener, server, TOKEN.into(), None)),
        }
    }

    fn post(&self, body: &Value) -> RequestBuilder {
        self.client
            .post(&self.url)
            .bearer_auth(TOKEN)
            .header("Accept", "application/json, text/event-stream")
            .json(body)
    }

    async fn open(&self) -> Session {
        let response = self.post(&initialize()).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let id = response.headers()[SESSION].to_str().unwrap().to_owned();
        let started = payload(response).await;
        assert_eq!(started["result"]["serverInfo"]["name"], "opendrive");
        let protocol = started["result"]["protocolVersion"]
            .as_str()
            .unwrap()
            .to_owned();
        let session = Session { id, protocol };
        let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let response = session
            .attach(self.post(&notification))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        session
    }

    async fn list(&self, session: &Session) -> Vec<Value> {
        let response = session
            .attach(self.post(&rpc("tools/list")))
            .send()
            .await
            .unwrap();
        payload(response).await["result"]["tools"]
            .as_array()
            .unwrap()
            .clone()
    }
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Session {
    fn attach(&self, request: RequestBuilder) -> RequestBuilder {
        request
            .header(SESSION, &self.id)
            .header(PROTOCOL, &self.protocol)
    }
}

fn rpc(method: &str) -> Value {
    json!({"jsonrpc":"2.0","id":2,"method":method})
}

async fn payload(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.text().await.unwrap();
    if let Some(data) = body
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim)
        .find(|data| !data.is_empty())
    {
        serde_json::from_str(data).expect("MCP SSE data is JSON")
    } else {
        serde_json::from_str(&body).expect("MCP response contains a JSON-RPC message")
    }
}

fn writable_server() -> (Bridge, Uuid, ExplorerServer) {
    let (bridge, _) = Bridge::new(Settings::default());
    let account = bridge
        .add_account(
            "Test".into(),
            "test@example.test".into(),
            "Test".into(),
            false,
        )
        .unwrap()
        .accounts[0]
        .id;
    bridge.set_mcp_writes(account, true).unwrap();
    let grant = SessionGrant::new(Some(account), true).unwrap();
    let server = ExplorerServer::new(bridge.clone(), grant);
    (bridge, account, server)
}

#[tokio::test]
async fn deleting_an_http_session_leaves_the_other_client_connected() {
    let gateway = Gateway::start(server());
    let first = gateway.open().await;
    let second = gateway.open().await;
    assert_ne!(first.id, second.id);
    let request = gateway.client.delete(&gateway.url).bearer_auth(TOKEN);
    let ended = first.attach(request).send().await.unwrap();
    assert!(ended.status().is_success());
    let closed = first
        .attach(gateway.post(&rpc("tools/list")))
        .send()
        .await
        .unwrap();
    assert_eq!(closed.status(), StatusCode::NOT_FOUND);
    assert!(gateway
        .list(&second)
        .await
        .iter()
        .any(|tool| tool["name"] == "diagnostics"));
}

#[tokio::test]
async fn session_id_does_not_replace_bearer_authentication() {
    let gateway = Gateway::start(server());
    let session = gateway.open().await;
    let request = gateway
        .client
        .post(&gateway.url)
        .header("Accept", "application/json, text/event-stream")
        .json(&rpc("tools/list"));
    let denied = session.attach(request).send().await.unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()["www-authenticate"], "Bearer");
    assert!(!gateway.list(&session).await.is_empty());
}

#[tokio::test]
async fn an_unknown_http_session_is_rejected() {
    let gateway = Gateway::start(server());
    let mut session = gateway.open().await;
    session.id = "invalid-session".into();
    let response = session
        .attach(gateway.post(&rpc("tools/list")))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn http_requests_enforce_body_limit_and_all_origin_headers() {
    let gateway = Gateway::start(server());
    let mut oversized = initialize();
    oversized["params"]["clientInfo"]["name"] = "x".repeat(65_536).into();
    let response = gateway.post(&oversized).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let local_origin = gateway.url.strip_suffix("/mcp").unwrap();
    let response = gateway
        .post(&initialize())
        .header("Origin", local_origin)
        .header("Origin", "https://foreign.example")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!gateway.list(&gateway.open().await).await.is_empty());
}

#[tokio::test]
async fn a_connected_client_sees_and_obeys_revoked_write_permissions() {
    let (bridge, account, server) = writable_server();
    let gateway = Gateway::start(server);
    let session = gateway.open().await;
    let advertised = gateway.list(&session).await;
    let rename = advertised
        .iter()
        .find(|tool| tool["name"] == "rename")
        .unwrap();
    assert_eq!(rename["inputSchema"]["required"], json!(["node", "name"]));
    assert_eq!(rename["inputSchema"]["additionalProperties"], false);
    bridge.set_mcp_writes(account, false).unwrap();
    assert!(gateway
        .list(&session)
        .await
        .iter()
        .all(|tool| tool["name"] != "rename"));
    let blocked = json!({
        "jsonrpc":"2.0","id":3,"method":"tools/call",
        "params":{"name":"rename","arguments":{"node":1,"name":"blocked"}},
    });
    let response = session.attach(gateway.post(&blocked)).send().await.unwrap();
    let result = payload(response).await;
    assert_eq!(result["result"]["isError"], true);
    assert_eq!(
        result["result"]["structuredContent"]["error"],
        "MCP writes are disabled for this account"
    );
}

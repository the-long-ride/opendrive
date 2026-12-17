//! Exercise the public OAuth flow with a recording launcher and loopback-only HTTP.
#![cfg(target_os = "linux")]

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use opendrive_auth::{AuthClient, AuthError, LoopbackError};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

const CASE: &str = "OPENDRIVE_OAUTH_FIXTURE_CASE";
const CAPTURE: &str = "OPENDRIVE_OAUTH_FIXTURE_URL";
const LIMIT: Duration = Duration::from_secs(8);

struct FixtureDir(PathBuf);

impl FixtureDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("od-oauth-fixture-{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for FixtureDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn oauth_launcher_preserves_pkce_and_rejects_unverified_callbacks() {
    if let Ok(case) = std::env::var(CASE) {
        let capture = PathBuf::from(std::env::var_os(CAPTURE).unwrap());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(LIMIT, run_case(&case, &capture))
                    .await
                    .expect("fake OAuth flow must finish promptly");
            });
        return;
    }

    let dir = FixtureDir::new();
    let record = dir.0.join("recording-launcher");
    let empty = dir.0.join("no-launcher");
    fs::create_dir(&record).unwrap();
    fs::create_dir(&empty).unwrap();
    let opener = record.join("xdg-open");
    fs::write(
        &opener,
        "#!/bin/sh\nprintf '%s' \"$1\" > \"$OPENDRIVE_OAUTH_FIXTURE_URL\"\n",
    )
    .unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o700)).unwrap();

    for case in ["success", "wrong-state", "denied", "no-launcher"] {
        let capture = dir.0.join(format!("recorded-{case}.url"));
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .arg("--exact")
            .arg("oauth_launcher_preserves_pkce_and_rejects_unverified_callbacks")
            .env_clear()
            .env(
                "PATH",
                if case == "no-launcher" {
                    &empty
                } else {
                    &record
                },
            )
            .env(CASE, case)
            .env(CAPTURE, &capture);
        // Preserve test-runtime and coverage plumbing, never credentials or proxies.
        for key in ["LD_LIBRARY_PATH", "LLVM_PROFILE_FILE"] {
            if let Some(value) = std::env::var_os(key) {
                child.env(key, value);
            }
        }
        let outcome = child.output().unwrap();
        assert!(
            outcome.status.success(),
            "{case}: {}{}",
            String::from_utf8_lossy(&outcome.stdout),
            String::from_utf8_lossy(&outcome.stderr),
        );
    }
}

async fn run_case(case: &str, capture: &Path) {
    let tokens = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let token_endpoint = format!("http://{}/token", tokens.local_addr().unwrap());
    let client = AuthClient::with_endpoints(
        "fixture-client".into(),
        "fixture-secret".into(),
        "http://127.0.0.1:1/authorize",
        token_endpoint,
    );
    if case == "no-launcher" {
        assert!(matches!(
            client.authorize(true).await,
            Err(AuthError::OAuth(ref error)) if error.contains("open browser")
        ));
        assert!(!capture.exists());
        assert_no_exchange(&tokens).await;
        return;
    }

    let (result, ()) = tokio::join!(
        client.authorize(true),
        reply_as_provider(case, capture, &tokens)
    );
    match case {
        "success" => assert_eq!(
            result.unwrap(),
            ("fixture-access".to_owned(), "fixture-refresh".to_owned()),
        ),
        "wrong-state" => assert!(matches!(
            result,
            Err(AuthError::Loopback(LoopbackError::BadRequest))
        )),
        "denied" => assert!(
            matches!(result, Err(AuthError::Loopback(ref e)) if e.to_string().contains("denied"))
        ),
        _ => unreachable!("unexpected fixture case"),
    }
}

async fn reply_as_provider(case: &str, capture: &Path, tokens: &TcpListener) {
    let auth_url = loop {
        if let Ok(raw) = fs::read_to_string(capture) {
            break Url::parse(&raw).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!(auth_url.host_str(), Some("127.0.0.1"));
    let authorization: HashMap<_, _> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(authorization["client_id"], "fixture-client");
    assert_eq!(authorization["code_challenge_method"], "S256");
    assert!(authorization["scope"].ends_with("drive.readonly"));
    assert!(authorization["state"].len() >= 16);
    let mut callback = Url::parse(&authorization["redirect_uri"]).unwrap();
    assert_eq!(callback.host_str(), Some("127.0.0.1"));
    assert_eq!(callback.path(), "/callback");
    if case == "denied" {
        callback
            .query_pairs_mut()
            .append_pair("error", "access_denied");
    } else {
        let state = if case == "success" {
            &authorization["state"]
        } else {
            "wrong"
        };
        callback
            .query_pairs_mut()
            .append_pair("code", "fixture-code")
            .append_pair("state", state);
    }
    let response = send_callback(&callback).await;
    if case == "success" {
        assert!(response.contains("Google Drive connected"));
        verify_exchange(tokens, &authorization).await;
    } else {
        let expected = if case == "wrong-state" {
            "Security state mismatch"
        } else {
            "Authorization was canceled or denied"
        };
        assert!(response.contains(expected));
        assert_no_exchange(tokens).await;
    }
}

async fn send_callback(url: &Url) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap()))
        .await
        .unwrap();
    let request = format!(
        "GET /callback?{} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        url.query().unwrap(),
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

async fn verify_exchange(listener: &TcpListener, authorization: &HashMap<String, String>) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert!(line.starts_with("POST /token "));
    let mut length = None;
    loop {
        line.clear();
        assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse().unwrap());
            }
        }
    }
    let mut body = vec![0; length.unwrap()];
    socket.read_exact(&mut body).await.unwrap();
    let form: HashMap<_, _> = url::form_urlencoded::parse(&body).into_owned().collect();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "fixture-code");
    assert_eq!(form["redirect_uri"], authorization["redirect_uri"]);
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes())),
        authorization["code_challenge"],
    );
    let body = r#"{"access_token":"fixture-access","refresh_token":"fixture-refresh"}"#;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len(),
    );
    socket
        .get_mut()
        .write_all(response.as_bytes())
        .await
        .unwrap();
}

async fn assert_no_exchange(listener: &TcpListener) {
    assert!(
        tokio::time::timeout(Duration::from_millis(150), listener.accept())
            .await
            .is_err()
    );
}

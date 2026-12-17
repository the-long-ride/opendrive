use super::{initialize, Bridge, ExplorerServer, SessionGrant, Settings};
use crate::runtime::mcp::transport::{
    bind_loopback, run_command, run_with_desktop, start_mcp, validate_http_token,
};

#[test]
fn cli_rejects_invalid_arguments_before_opening_local_data() {
    let account = "12345678-1234-1234-1234-123456789abc";
    for (args, error) in [
        (vec!["unknown"], "Usage: opendrive mcp"),
        (vec!["--account"], "Provide an account UUID"),
        (vec!["--account", "bad"], "invalid"),
        (vec!["--account", account, "--account", account], "Usage:"),
        (
            vec!["--write"],
            "A write grant requires one explicit account",
        ),
        (vec!["--write", "--write"], "Usage:"),
        (vec!["--desktop"], "--desktop requires --http PORT"),
        (vec!["--desktop", "--desktop"], "Usage:"),
        (vec!["--http"], "Provide a loopback port"),
        (vec!["--http", "65536"], "too large"),
        (vec!["--http", "0", "--http", "0"], "Usage:"),
    ] {
        let result = run_command(args.into_iter().map(str::to_owned).collect());
        let message = result.unwrap_err().to_string();
        assert!(message.contains(error), "{message}");
    }
    assert!(validate_http_token(Err(std::env::VarError::NotPresent))
        .unwrap_err()
        .to_string()
        .contains("OPENDRIVE_MCP_TOKEN"));
    assert!(validate_http_token(Ok("short".into())).is_err());
    assert!(validate_http_token(Ok("no spaces in a bearer test credential".into())).is_err());
    let token = "abcdefghijklmnopqrstuvwxyz012345";
    assert_eq!(validate_http_token(Ok(token.into())).unwrap(), token);
}

#[test]
fn desktop_owns_the_loopback_server_for_the_lifetime_of_its_window() {
    let (bridge, _) = Bridge::new(Settings::default());
    let grant = SessionGrant::new(None, false)
        .unwrap()
        .bind(&bridge)
        .unwrap();
    let server = ExplorerServer::new(bridge.clone(), grant).with_desktop_mount();
    let listener = bind_loopback(0).unwrap();
    let address = listener.local_addr().unwrap();
    assert!(address.ip().is_loopback());
    assert!(bind_loopback(address.port()).is_err());
    use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let token = uuid::Uuid::new_v4().simple().to_string();
    let timeout = Duration::from_secs(5);
    let mut original_connection = None;
    run_with_desktop(bridge, server, listener, token.clone(), |bridge| {
        assert!(bridge.state_snapshot().accounts.is_empty());
        let body = initialize().to_string();
        let mut peer = TcpStream::connect_timeout(&address, timeout)?;
        peer.set_read_timeout(Some(timeout))?;
        peer.set_write_timeout(Some(timeout))?;
        write!(
            peer,
            "POST /mcp HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
            body.len(),
        )?;

        let mut peer = BufReader::new(peer);
        let mut line = String::new();
        peer.read_line(&mut line)?;
        assert!(line.starts_with("HTTP/1.1 200 "), "{line:?}");
        let mut mcp_session = false;
        loop {
            line.clear();
            assert_ne!(peer.read_line(&mut line)?, 0, "response closed during headers");
            if line == "\r\n" {
                break;
            }
            assert!(!line.trim().eq_ignore_ascii_case("connection: close"));
            mcp_session |= line
                .split_once(':')
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"));
        }
        assert!(mcp_session, "the live desktop must initialize a real MCP session");
        original_connection = Some(peer);
        Ok(())
    })
    .unwrap();

    // Joining the service worker must close the authenticated connection to
    // this listener. A new connection to its numeric port could reach a
    // completely different listener if the OS has already recycled the port.
    const RESPONSE_LIMIT: u64 = 64 * 1024;
    let mut remaining = Vec::new();
    let closed = original_connection
        .unwrap()
        .take(RESPONSE_LIMIT)
        .read_to_end(&mut remaining);
    match closed {
        Ok(size) => assert!((size as u64) < RESPONSE_LIMIT, "server did not close"),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) => {}
        Err(error) => panic!("original desktop connection remained active: {error}"),
    }
    // The worker has joined and its original client reached EOF/reset. As
    // a separate check, the old instance's unique credential cannot initialize a new
    // session even if a different process now owns this port number.
    crate::runtime::cli::run_async(async {
        let fresh = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(1))
            .build()?
            .post(format!("http://{address}/mcp"))
            .bearer_auth(&token)
            .header("Accept", "application/json, text/event-stream")
            .json(&initialize())
            .send()
            .await;
        assert!(
            !fresh.is_ok_and(|reply| {
                reply.status().is_success() && reply.headers().contains_key("mcp-session-id")
            }),
            "the old desktop MCP credential still initializes a session"
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn startup_authorizes_the_account_before_binding_http() {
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
    let listener = bind_loopback(0).unwrap();
    let port = listener.local_addr().unwrap().port();
    let http = Some((port, "abcdefghijklmnopqrstuvwxyz012345".into()));
    let missing_account = SessionGrant::new(Some(uuid::Uuid::new_v4()), false).unwrap();
    let error = start_mcp(bridge.clone(), missing_account, http.clone(), false).unwrap_err();
    assert_eq!(error.to_string(), "Account unavailable");
    let grant = SessionGrant::new(Some(account), true).unwrap();
    let missing_permission =
        start_mcp(bridge.clone(), grant.clone(), http.clone(), false).unwrap_err();
    assert_eq!(
        missing_permission.to_string(),
        "MCP writes are disabled for this account"
    );
    bridge.set_mcp_writes(account, true).unwrap();
    for desktop in [false, true] {
        let busy = start_mcp(bridge.clone(), grant.clone(), http.clone(), desktop).unwrap_err();
        assert_eq!(
            busy.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::AddrInUse
        );
    }
}

#[test]
fn standalone_stdio_initializes_without_using_the_local_profile() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    const CHILD: &str = "OPENDRIVE_TEST_STDIO_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let (bridge, _) = Bridge::new(Settings::default());
        start_mcp(bridge, SessionGrant::new(None, false).unwrap(), None, false).unwrap();
        return;
    }
    let module = module_path!().split_once("::").unwrap().1;
    let test_name =
        format!("{module}::standalone_stdio_initializes_without_using_the_local_profile");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test_name, "--nocapture"])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                let _ = tx.send(value);
            }
        }
    });
    let mut stdin = child.stdin.take().unwrap();
    let request = initialize();
    writeln!(stdin, "{request}").unwrap();
    let result = rx.recv_timeout(Duration::from_secs(8));
    if result.is_ok() {
        writeln!(
            stdin,
            "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}"
        )
        .unwrap();
    }
    drop(stdin);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    reader.join().unwrap();
    assert!(status.success());
    assert_eq!(result.unwrap()["result"]["serverInfo"]["name"], "opendrive");
}

use super::*;
use opendrive_core::Settings;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::net::TcpListener;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn avatar_requests_reject_untrusted_urls_before_opening_a_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = reqwest::Proxy::all(format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let client = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();

    for url in [
        "bad URL",
        "file:///avatar.png",
        "http://googleusercontent.com/avatar.png",
        "https://googleusercontent.com:444/avatar.png",
        "https://alice@googleusercontent.com/avatar.png",
        "https://:secret@googleusercontent.com/avatar.png",
        "https://googleusercontent.com.invalid.example/avatar.png",
    ] {
        assert!(fetch_owner_avatar(&client, url).await.is_none(), "{url}");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "{url} opened a connection"
        );
    }

    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let proxy = tokio::spawn(async move {
        let mut attempted_hosts = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut request)
                .await
                .unwrap();
            attempted_hosts.push(request.split_whitespace().nth(1).unwrap().to_owned());
            stream
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        }
        attempted_hosts
    });
    for url in [
        "https://googleusercontent.com/avatar.png",
        "https://photos.googleusercontent.com/avatar.png",
    ] {
        assert!(fetch_owner_avatar(&client, url).await.is_none());
    }
    let attempted_hosts = tokio::time::timeout(Duration::from_secs(3), proxy)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        attempted_hosts,
        [
            "googleusercontent.com:443",
            "photos.googleusercontent.com:443"
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_invite_checks_write_access_again_after_acquiring_the_file_lock() {
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let account = bridge
        .add_account("One".into(), "one@example.test".into(), "one".into(), false)
        .unwrap()
        .accounts[0]
        .id;
    let root = bridge.explorer_root_node(account).unwrap() as i64;
    let store = engine.store();
    let mut file = store.lock().get_node(root).unwrap().unwrap();
    file.id = 0;
    file.parent_id = Some(root);
    file.drive_id = "shared-file".into();
    let node = store.lock().upsert_node(&file).unwrap() as NodeId;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}/drive/v3", listener.local_addr().unwrap());
    engine.set_drive_client(
        account,
        DriveClient::with_base_urls("tok".into(), &base, &base),
    );

    let file_lock = bridge.file_mutation_locks.for_file(&file.drive_id);
    let guard = file_lock.lock().await;
    let pending_invite = tokio::task::spawn_blocking({
        let bridge = bridge.clone();
        move || {
            let recipients = InviteRecipients::parse("person@example.test").unwrap();
            bridge.explorer_invite(account, node, &recipients, ShareRole::Viewer)
        }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while Arc::strong_count(&file_lock) == 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    bridge
        .controller_handle()
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(account)
        .unwrap()
        .read_only = true;
    drop(guard);

    let result = tokio::time::timeout(Duration::from_secs(5), pending_invite)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap_err(), "account is read-only");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

//! A resumed upload must return verifiable metadata before a local clear.

use axum::http::{header, StatusCode};
use axum::routing::{post, put};
use axum::Router;
use opendrive_drive::DriveClient;
use opendrive_store::Store;
use opendrive_sync::{Kind, SyncEngine, VfsEngine};
use std::ffi::OsStr;
use std::fs;
use uuid::Uuid;

async fn upload_server(
    status: StatusCode,
    body: &'static str,
) -> (DriveClient, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let location = format!("http://{addr}/session");
    let start = move || {
        let location = location.clone();
        async move { (StatusCode::OK, [(header::LOCATION, location)]) }
    };
    let finish = move || async move {
        let headers = [(header::CONTENT_TYPE, "application/json")];
        (status, headers, body)
    };
    let router = Router::new()
        .route("/files", post(start.clone()))
        .route("/files/{id}", axum::routing::patch(start))
        .route("/session", put(finish));
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let url = format!("http://{addr}");
    let client = DriveClient::with_base_urls("token".into(), &url, &url);
    (client, task)
}

#[tokio::test]
async fn incomplete_or_invalid_upload_receipts_leave_local_content_intact() {
    for (status, body, expected) in [
        (
            StatusCode::PERMANENT_REDIRECT,
            "",
            "upload completed without file metadata",
        ),
        (
            StatusCode::OK,
            r#"{"id":"","name":"note.txt","mimeType":"text/plain"}"#,
            "remote drive returned empty file id",
        ),
    ] {
        let (client, task) = upload_server(status, body).await;
        let dir = tempfile::tempdir().unwrap();
        let e = SyncEngine::new(Store::open_in_memory().unwrap());
        let account = Uuid::new_v4();
        let root = e.seed_root_account(account, "Work").unwrap();
        e.set_drive_client(account, client);
        let source = dir.path().join("note.txt");
        for data in [&b""[..], &b"hello"[..]] {
            fs::write(&source, data).unwrap();
            let result = e.sync_up_local_path(account, root, &source, None).await;
            let error = result.unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
            assert_eq!(fs::read(&source).unwrap(), data);
            assert!(e.list_cached_children(root).unwrap().is_empty());
        }

        let node = e
            .create(root, OsStr::new("note.txt"), Kind::File)
            .await
            .unwrap();
        {
            let store = e.store().lock();
            let mut row = store.get_node(node.id as i64).unwrap().unwrap();
            row.drive_id = "existing".into();
            store.upsert_node(&row).unwrap();
            store.mark_node_uploads_done(row.id).unwrap();
        }
        let mount = Some(dir.path());
        let result = e
            .sync_up_and_clear_local(account, root, node.id, mount)
            .await;
        let error = result.unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
        assert_eq!(fs::read(source).unwrap(), b"hello");
        task.abort();
    }
}

#[tokio::test]
async fn folder_creation_requires_a_completed_upload_response() {
    let (client, task) = upload_server(StatusCode::PERMANENT_REDIRECT, "").await;
    let dir = tempfile::tempdir().unwrap();
    let e = SyncEngine::new(Store::open_in_memory().unwrap());
    let account = Uuid::new_v4();
    let root = e.seed_root_account(account, "Work").unwrap();
    e.set_drive_client(account, client);
    let source = dir.path().join("folder");
    fs::create_dir(&source).unwrap();
    let result = e.sync_up_local_path(account, root, &source, None).await;
    let error = result.unwrap_err().to_string();
    let expected = "folder creation returned no metadata";
    assert!(error.contains(expected), "{error}");
    assert!(source.is_dir());
    assert!(e.list_cached_children(root).unwrap().is_empty());
    task.abort();
}

#[tokio::test]
async fn rejected_upload_chunks_and_invalid_parent_are_reported() {
    let (client, task) = upload_server(StatusCode::FORBIDDEN, "{}").await;
    let dir = tempfile::tempdir().unwrap();
    let e = SyncEngine::new(Store::open_in_memory().unwrap());
    let account = Uuid::new_v4();
    let root = e.seed_root_account(account, "Work").unwrap();
    e.set_drive_client(account, client);
    let source = dir.path().join("note.txt");
    fs::write(&source, b"hello").unwrap();
    let result = e.sync_up_local_path(account, root, &source, None).await;
    assert!(result.is_err());
    let missing = root + 10_000;
    let result = e.sync_up_local_path(account, missing, &source, None).await;
    assert!(result.is_err());
    let source_dir = std::path::Path::new(".");
    let result = e.sync_up_local_path(account, root, source_dir, None).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("invalid source file name"), "{error}");
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let result = e.sync_up_local_path(account, root, &folder, None).await;
    assert!(result.is_err());
    assert_eq!(fs::read(source).unwrap(), b"hello");
    assert!(e.list_cached_children(root).unwrap().is_empty());
    task.abort();
}

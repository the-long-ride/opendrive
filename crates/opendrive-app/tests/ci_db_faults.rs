//! Inject SQLite failures into an isolated sync engine and verify error propagation.

use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::{NodeState, Store};
use opendrive_sync::{Kind, NodeId, SyncEngine, VfsEngine};
use rusqlite::Connection;
use std::ffi::OsStr;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;
use uuid::Uuid;

struct Fixture {
    engine: SyncEngine,
    db: Connection,
    account: Uuid,
    root: NodeId,
    file: NodeId,
    folder: NodeId,
    server: tokio::task::JoinHandle<()>,
    dir: TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meta.db");
        let engine = SyncEngine::new(Store::open(path.to_str().unwrap()).unwrap());
        let db = Connection::open(path).unwrap();
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Work").unwrap();
        let drive = Arc::new(FakeDrive::new());
        let folder_mime = "application/vnd.google-apps.folder";
        for (id, name, mime, content) in [
            ("f1", "Note.txt", "text/plain", &b"abc"[..]),
            ("d1", "Folder", folder_mime, &b""[..]),
        ] {
            drive.add_file(FakeFile {
                id: id.into(),
                name: name.into(),
                mime_type: mime.into(),
                size: content.len() as u64,
                parents: vec!["root".into()],
                trashed: false,
                content: content.to_vec(),
                head_revision_id: Some("r1".into()),
            });
        }
        let (addr, server) = FakeDriveServer::start(drive).await;
        let client = DriveClient::with_base_urls(
            "token".into(),
            format!("http://{addr}/drive/v3"),
            format!("http://{addr}/upload/drive/v3"),
        );
        engine.set_drive_client(account, client);
        engine.hydrate_folder(account, root).await.unwrap();
        let children = engine.list_cached_children(root).unwrap();
        let file = children.iter().find(|n| n.drive_id == "f1").unwrap();
        let folder = children.iter().find(|n| n.drive_id == "d1").unwrap();
        let (file, folder) = (file.id as NodeId, folder.id as NodeId);
        Self {
            engine,
            db,
            account,
            root,
            file,
            folder,
            server,
            dir,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn db_error<T, E: std::fmt::Display>(result: Result<T, E>, expected: &str) {
    match result {
        Ok(_) => panic!("operation unexpectedly succeeded"),
        Err(error) => assert!(error.to_string().contains(expected), "{error}"),
    }
}

#[tokio::test]
async fn metadata_loss_is_reported_by_readers_and_mutators() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let path = f.dir.path();
    let missing = "no such table";
    e.enqueue_upload(n as i64, "update", None).unwrap();
    f.db.execute_batch("DROP TABLE nodes").unwrap();

    db_error(e.get_node(n), missing);
    db_error(e.list_cached_children(r), missing);
    let result = e.list_explorer_nodes(a, r, true).await;
    db_error(result, missing);
    db_error(e.hydrate_folder(a, r).await, missing);
    db_error(e.list(r, None).await, missing);
    let result = e.lookup(r, OsStr::new("Note.txt")).await;
    db_error(result, missing);
    db_error(e.stat(n).await, missing);
    db_error(e.read(n, 0, 3).await, missing);
    db_error(e.set_pinned(n, true).await, missing);
    db_error(e.write(n, 0, b"local").await, missing);
    let result = e.create(r, OsStr::new("new"), Kind::File).await;
    db_error(result, missing);
    let result = e.rename(n, r, OsStr::new("new")).await;
    db_error(result, missing);
    db_error(e.remove(n).await, missing);
    let result = e.seed_root_account(Uuid::new_v4(), "Other");
    db_error(result, missing);
    db_error(e.seed_shared_with_me_root(a), missing);
    db_error(e.process_one_upload().await, missing);
    db_error(e.flush_account_uploads(a).await, missing);
    let result = e.delete_node_everywhere(a, r, n, None).await;
    db_error(result, missing);
    let result = e.rename_node_everywhere(a, r, n, "new", None).await;
    db_error(result, missing);
    let result = e.move_node_everywhere(a, r, n, f.folder, None).await;
    db_error(result, missing);
    let result = e.copy_node_everywhere(a, r, n, r, None, path).await;
    db_error(result, missing);
    let result = e.sync_down_node(a, r, n, None, path).await;
    db_error(result, missing);
    let source = path.join("local.txt");
    fs::write(&source, b"local").unwrap();
    let result = e.sync_up_local_path(a, r, &source, None).await;
    db_error(result, missing);
    assert_eq!(fs::read(source).unwrap(), b"local");
    assert!(e.unindexed_local_files(r, r, path, |rows| rows).is_none());
}

#[tokio::test]
async fn missing_cache_index_prevents_unverified_clear_and_copy() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let path = f.dir.path();
    let local = path.join("Note.txt");
    fs::write(&local, b"local edit").unwrap();
    f.db.execute_batch("DROP TABLE cache_files").unwrap();

    let result = e.sync_up_and_clear_local(a, r, n, Some(path)).await;
    db_error(result, "no such table");
    assert_eq!(fs::read(&local).unwrap(), b"local edit");
    let result = e.sync_up_node(a, r, n, Some(path)).await;
    db_error(result, "no such table");
    let result = e.copy_node_everywhere(a, r, n, r, Some(path), path).await;
    db_error(result, "no such table");
    let result = e.delete_node_everywhere(a, r, n, Some(path)).await;
    db_error(result, "no such table");
    assert_eq!(fs::read(local).unwrap(), b"local edit");
    db_error(e.evict_to(0), "no such table");
    let result = e.sync_down_node(a, r, n, None, path).await;
    db_error(result, "no such table");
}

#[tokio::test]
async fn unavailable_queue_and_change_token_tables_fail_explicitly() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let sql = "DROP TABLE upload_queue; DROP TABLE change_tokens";
    f.db.execute_batch(sql).unwrap();

    let result = e.enqueue_upload(n as i64, "update", None);
    db_error(result, "no such table");
    db_error(e.process_one_upload().await, "no such table");
    let result = e.flush_account_uploads(a).await;
    db_error(result, "no such table");
    let result = e.sync_up_node(a, r, n, None).await;
    db_error(result, "no such table");
    let result = e.sync_up_and_clear_local(a, r, n, None).await;
    db_error(result, "no such table");
    db_error(e.poll_changes(a).await, "no such table");
    assert_eq!(e.stats().await.queue_depth, 0);
}

#[tokio::test]
async fn node_id_allocation_failure_is_propagated() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let path = f.dir.path();
    let sql = "DELETE FROM nodes WHERE drive_id='sharedWithMe'; DROP TABLE node_sequence";
    f.db.execute_batch(sql).unwrap();

    let result = e.seed_root_account(Uuid::new_v4(), "Other");
    db_error(result, "no such table");
    let result = e.seed_shared_with_me_root(Uuid::new_v4());
    db_error(result, "no such table");
    let result = e.create(r, OsStr::new("new"), Kind::File).await;
    db_error(result, "no such table");
    let result = e.copy_node_everywhere(a, r, n, r, None, path).await;
    db_error(result, "no such table");
    let source = path.join("local.txt");
    fs::write(&source, b"local").unwrap();
    let result = e.sync_up_local_path(a, r, &source, None).await;
    db_error(result, "no such table");
    let folder = path.join("new-folder");
    fs::create_dir(&folder).unwrap();
    let result = e.sync_up_local_path(a, r, &folder, None).await;
    db_error(result, "no such table");
    db_error(e.hydrate_folder(a, r).await, "no such table");
    assert_eq!(fs::read(source).unwrap(), b"local");
}

#[tokio::test]
async fn rejected_metadata_writes_do_not_report_success() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let path = f.dir.path();
    let mut node = e.get_node(n).unwrap().unwrap();
    node.state = NodeState::Dirty;
    e.store().lock().upsert_node(&node).unwrap();
    let local = path.join("Note.txt");
    fs::write(&local, b"local edit").unwrap();

    let sql = "CREATE TRIGGER reject_insert BEFORE INSERT ON nodes
         BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;
         CREATE TRIGGER reject_update BEFORE UPDATE ON nodes
         BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;";
    f.db.execute_batch(sql).unwrap();
    let error = "fixture write failure";
    let result = e.seed_root_account(Uuid::new_v4(), "Other");
    db_error(result, error);
    let result = e.seed_shared_with_me_root(Uuid::new_v4());
    db_error(result, error);
    let result = e.create(r, OsStr::new("new"), Kind::File).await;
    db_error(result, error);
    db_error(e.write(n, 0, b"local").await, error);
    db_error(e.set_pinned(n, true).await, error);
    db_error(e.rename(n, r, OsStr::new("new")).await, error);
    db_error(e.remove(n).await, error);
    let result = e.sync_up_node(a, r, n, Some(path)).await;
    db_error(result, error);
    let result = e.sync_up_and_clear_local(a, r, n, Some(path)).await;
    db_error(result, error);
    assert_eq!(fs::read(&local).unwrap(), b"local edit");
    let result = e.copy_node_everywhere(a, r, n, r, Some(path), path).await;
    db_error(result, error);
    let result = e.rename_node_everywhere(a, r, n, "other", None).await;
    db_error(result, error);
    let result = e.move_node_everywhere(a, r, n, f.folder, None).await;
    db_error(result, error);
    let source = path.join("new.txt");
    fs::write(&source, b"new").unwrap();
    let result = e.sync_up_local_path(a, r, &source, None).await;
    db_error(result, error);
    let folder = path.join("new-folder");
    fs::create_dir(&folder).unwrap();
    let result = e.sync_up_local_path(a, r, &folder, None).await;
    db_error(result, error);
    db_error(e.hydrate_folder(a, r).await, error);
    let result = e.delete_node_everywhere(a, r, n, None).await;
    db_error(result, error);
    assert_eq!(fs::read(local).unwrap(), b"local edit");
}

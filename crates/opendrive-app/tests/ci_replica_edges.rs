//! Fault injection at the boundaries between metadata, replicas, and Drive.

use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::{NodeState, Store};
use opendrive_sync::{NodeId, SyncEngine, SyncError};
use rusqlite::Connection;
use std::fs;
use std::path::Path;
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
    child: NodeId,
    drive: Arc<FakeDrive>,
    server: tokio::task::JoinHandle<()>,
    dir: TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meta.db");
        let store = Store::open(path.to_str().unwrap()).unwrap();
        let engine = SyncEngine::new(store);
        let db = Connection::open(path).unwrap();
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Work").unwrap();
        let drive = Arc::new(FakeDrive::new());
        let mime = "application/vnd.google-apps.folder";
        for (id, name, mime, parent, data) in [
            ("f1", "Note.txt", "text/plain", "root", &b"abc"[..]),
            ("d1", "Folder", mime, "root", &b""[..]),
            ("f2", "Child.txt", "text/plain", "d1", &b"xyz"[..]),
        ] {
            drive.add_file(FakeFile {
                id: id.into(),
                name: name.into(),
                mime_type: mime.into(),
                size: data.len() as u64,
                parents: vec![parent.into()],
                trashed: false,
                content: data.to_vec(),
                head_revision_id: Some("r1".into()),
            });
        }
        let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
        let client = DriveClient::with_base_urls(
            "token".into(),
            format!("http://{addr}/drive/v3"),
            format!("http://{addr}/upload/drive/v3"),
        );
        engine.set_drive_client(account, client);
        engine.hydrate_folder(account, root).await.unwrap();
        let find = |id: &str| {
            let st = engine.store().lock();
            let node = st.find_by_drive_id(account, id).unwrap().unwrap();
            node.id as NodeId
        };
        let file = find("f1");
        let folder = find("d1");
        engine.hydrate_folder(account, folder).await.unwrap();
        let child = find("f2");
        Self {
            engine,
            db,
            account,
            root,
            file,
            folder,
            child,
            drive,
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

#[tokio::test]
async fn malformed_child_metadata_prevents_recursive_operations() {
    let f = Fixture::new().await;
    let (e, a, r, n, d) = (&f.engine, f.account, f.root, f.file, f.folder);
    let sql = "UPDATE nodes SET size=x'ff' WHERE id=?1";
    f.db.execute(sql, [f.child as i64]).unwrap();
    let path = f.dir.path();
    let src = path.join("Local.txt");
    fs::write(&src, b"local").unwrap();

    assert!(e.get_node(d).unwrap().is_some());
    let result = e.list_explorer_nodes(a, d, false).await;
    assert!(result.is_err());
    let result = e.sync_down_node(a, r, d, None, path).await;
    assert!(result.is_err());
    let result = e.sync_up_node(a, r, d, None).await;
    assert!(result.is_err());
    let result = e.sync_up_and_clear_local(a, r, d, None).await;
    assert!(result.is_err());
    let result = e.delete_node_everywhere(a, r, d, None).await;
    assert!(result.is_err());
    let result = e.copy_node_everywhere(a, r, d, r, None, path).await;
    assert!(result.is_err());
    let result = e.copy_node_everywhere(a, r, n, d, None, path).await;
    assert!(result.is_err());
    let result = e.move_node_everywhere(a, r, n, d, None).await;
    assert!(result.is_err());
    let result = e.sync_up_local_path(a, d, &src, None).await;
    assert!(result.is_err());
    assert!(!f.drive.get_file("d1").unwrap().trashed);
    assert_eq!(fs::read(src).unwrap(), b"local");
}

#[tokio::test]
async fn blocked_copy_destination_and_cache_index_preserve_source_bytes() {
    let f = Fixture::new().await;
    let (e, a, r, n, d) = (&f.engine, f.account, f.root, f.file, f.folder);
    let path = f.dir.path();
    let source = path.join("Note.txt");
    let parent = path.join("Folder");
    let dest = parent.join("Note.txt");
    fs::write(&source, b"abc").unwrap();
    fs::write(&parent, b"blocker").unwrap();

    let result = e.copy_node_everywhere(a, r, n, d, Some(path), path).await;
    assert!(matches!(result, Err(SyncError::Io(_))));
    assert_eq!(fs::read(&parent).unwrap(), b"blocker");
    fs::remove_file(&parent).unwrap();
    fs::create_dir_all(&dest).unwrap();

    let result = e.copy_node_everywhere(a, r, n, d, Some(path), path).await;
    assert!(matches!(result, Err(SyncError::Io(_))));
    assert!(dest.is_dir());
    fs::remove_dir(&dest).unwrap();

    let sql = "CREATE TRIGGER reject_cache BEFORE INSERT ON cache_files
        BEGIN SELECT RAISE(ABORT, 'cache write blocked'); END;";
    f.db.execute_batch(sql).unwrap();
    let result = e.copy_node_everywhere(a, r, n, d, Some(path), path).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("cache write blocked"), "{error}");
    assert_eq!(fs::read(source).unwrap(), b"abc");
}

#[tokio::test]
async fn local_relocation_errors_do_not_discard_the_source_file() {
    let f = Fixture::new().await;
    let (e, a, r, n, d) = (&f.engine, f.account, f.root, f.file, f.folder);
    let path = f.dir.path();
    let source = path.join("Note.txt");
    let blocked = path.join("Blocked.txt");
    fs::write(&source, b"abc").unwrap();
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("keep"), b"keep").unwrap();

    let operation = e.rename_node_everywhere(a, r, n, "Blocked.txt", Some(path));
    let result = operation.await;
    assert!(matches!(result, Err(SyncError::Io(_))));
    assert_eq!(fs::read(&source).unwrap(), b"abc");
    assert_eq!(fs::read(blocked.join("keep")).unwrap(), b"keep");

    // The cloud rename succeeded; restore it before exercising a blocked move.
    e.rename_node_everywhere(a, r, n, "Note.txt", None)
        .await
        .unwrap();
    let parent = path.join("Folder");
    fs::write(&parent, b"blocker").unwrap();
    let result = e.move_node_everywhere(a, r, n, d, Some(path)).await;
    assert!(matches!(result, Err(SyncError::Io(_))));
    assert_eq!(fs::read(source).unwrap(), b"abc");
    assert_eq!(fs::read(parent).unwrap(), b"blocker");
}

#[tokio::test]
async fn cache_state_write_failures_are_not_reported_as_success() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let missing = f.dir.path().join("missing");
    {
        let st = e.store().lock();
        let path = missing.to_str().unwrap();
        st.set_cache_entry(n as i64, path, 3, false).unwrap();
        st.update_node_state(n as i64, NodeState::Cached, Some(false))
            .unwrap();
    }
    let sql = "CREATE TRIGGER reject_cache_delete BEFORE DELETE ON cache_files
        BEGIN SELECT RAISE(ABORT, 'cache delete blocked'); END;";
    f.db.execute_batch(sql).unwrap();
    let error = e.evict_to(0).unwrap_err().to_string();
    assert!(error.contains("cache delete blocked"), "{error}");
    assert_eq!(e.store().lock().cache_bytes_total().unwrap(), 3);
    let sql = "DROP TRIGGER reject_cache_delete";
    f.db.execute_batch(sql).unwrap();

    let sql = "CREATE TRIGGER reject_state BEFORE UPDATE ON nodes
        BEGIN SELECT RAISE(ABORT, 'state update blocked'); END;";
    f.db.execute_batch(sql).unwrap();
    let result = e.sync_up_and_clear_local(a, r, n, None).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("state update blocked"), "{error}");
}

#[tokio::test]
async fn local_scanner_rejects_invalid_folder_ancestry_and_non_directory_roots() {
    let f = Fixture::new().await;
    let (e, r, n, d) = (&f.engine, f.root, f.file, f.folder);
    let mount = f.dir.path().join("mount");
    fs::create_dir(&mount).unwrap();
    let scan = |folder, path: &Path| e.unindexed_local_files(r, folder, path, |v| v);
    assert!(scan(n, &mount).is_none());
    assert!(scan(u64::MAX / 2, &mount).is_none());
    assert!(scan(r, &mount.join("missing")).is_none());
    let not_dir = mount.join("regular");
    fs::write(&not_dir, b"file").unwrap();
    assert!(scan(r, &not_dir).is_none());

    let mut folder = e.get_node(d).unwrap().unwrap();
    folder.parent_id = Some(folder.id);
    e.store().lock().upsert_node(&folder).unwrap();
    assert!(scan(d, &mount).is_none());
    folder.parent_id = None;
    e.store().lock().upsert_node(&folder).unwrap();
    assert!(scan(d, &mount).is_none());
    folder.parent_id = Some(r as i64);
    for name in ["..", "outside/child"] {
        folder.name = name.into();
        folder.display_name = name.into();
        e.store().lock().upsert_node(&folder).unwrap();
        assert!(scan(d, &mount).is_none());
    }
    folder.name = "Folder".into();
    folder.display_name = "Folder".into();
    e.store().lock().upsert_node(&folder).unwrap();
    #[cfg(unix)]
    {
        let outside = f.dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let link = mount.join("Folder");
        std::os::unix::fs::symlink(outside, link).unwrap();
        assert!(scan(d, &mount).is_none());
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStringExt;
        let invalid = std::ffi::OsString::from_vec(vec![0xff]);
        fs::write(mount.join(invalid), b"file").unwrap();
        let files = scan(r, &mount).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "regular");
    }
}

#[tokio::test]
async fn selected_clear_preserves_replica_when_remote_verification_fails() {
    let f = Fixture::new().await;
    let (e, a, r, n) = (&f.engine, f.account, f.root, f.file);
    let path = f.dir.path();
    let local = path.join("Note.txt");
    fs::write(&local, b"abc").unwrap();

    assert!(f.drive.trash("f1"));
    let result = e.sync_selected_node(a, r, n, Some(path), true).await;
    assert!(matches!(result, Err(SyncError::NotFound)));
    assert_eq!(fs::read(&local).unwrap(), b"abc");

    f.drive.set_forced_error(Some(403));
    let result = e.sync_selected_node(a, r, n, Some(path), true).await;
    assert!(result.is_err());
    assert_eq!(fs::read(&local).unwrap(), b"abc");

    f.db.execute_batch("DROP TABLE upload_queue").unwrap();
    let result = e.sync_selected_node(a, r, n, Some(path), true).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("no such table"), "{error}");
    assert_eq!(fs::read(local).unwrap(), b"abc");
}

//! Folder sync-down uses safe local paths and commits pin state only on success.
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::{NodeState, Store};
use opendrive_sync::SyncEngine;
use std::sync::Arc;
use uuid::Uuid;

struct Fixture {
    engine: SyncEngine,
    drive: Arc<FakeDrive>,
    account: Uuid,
    root: u64,
    folder: u64,
    dir: std::path::PathBuf,
    server: tokio::task::JoinHandle<()>,
}

fn remote(id: &str, name: &str, parent: &str, folder: bool) -> FakeFile {
    FakeFile {
        id: id.into(),
        name: name.into(),
        mime_type: if folder {
            "application/vnd.google-apps.folder"
        } else {
            "text/plain"
        }
        .into(),
        size: if folder { 0 } else { 4 },
        parents: vec![parent.into()],
        trashed: false,
        content: if folder { Vec::new() } else { b"data".to_vec() },
        head_revision_id: None,
    }
}

impl Fixture {
    async fn new(entries: Vec<FakeFile>) -> Self {
        let drive = Arc::new(FakeDrive::new());
        drive.add_file(remote("outer", "cloud_folder", "root", true));
        for entry in entries {
            drive.add_file(entry);
        }
        let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
        let account = Uuid::new_v4();
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        engine.set_drive_client(
            account,
            DriveClient::with_base_urls(
                "test-access".into(),
                format!("http://{addr}/drive/v3"),
                format!("http://{addr}/upload/drive/v3"),
            ),
        );
        let root = engine.seed_root_account(account, "root").unwrap();
        engine.hydrate_folder(account, root).await.unwrap();
        let folder = engine.resolve_remote_path(root, "cloud_folder").unwrap();
        Self {
            engine,
            drive,
            account,
            root,
            folder,
            dir: std::env::temp_dir().join(format!("od-sync-down-{}", Uuid::new_v4())),
            server,
        }
    }

    async fn download(
        &self,
    ) -> opendrive_sync::Result<(opendrive_sync::SyncSummary, Option<std::path::PathBuf>)> {
        self.engine
            .sync_down_node(
                self.account,
                self.root,
                self.folder,
                Some(&self.dir.join("mount")),
                &self.dir.join("cache"),
            )
            .await
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
async fn cloud_folder_downloads_a_long_valid_descendant_into_missing_parents() {
    let leaf = format!("{}.txt", "x".repeat(232));
    let f = Fixture::new(vec![
        remote("nested", "child_folder", "outer", true),
        remote("file", &leaf, "nested", false),
    ])
    .await;
    let (summary, path) = f
        .download()
        .await
        .expect("a valid destination must not inherit the temp suffix");
    let path = path.unwrap();
    assert_eq!(summary.downloaded_files, 1);
    assert_eq!(
        std::fs::read(path.join("child_folder").join(leaf)).unwrap(),
        b"data"
    );
    assert!(f.engine.get_node(f.folder).unwrap().unwrap().pinned);
}

#[tokio::test]
async fn blocked_directory_does_not_report_sync_success_or_pin_the_folder() {
    let f = Fixture::new(Vec::new()).await;
    std::fs::create_dir_all(f.dir.join("mount")).unwrap();
    let target = f.dir.join("mount/cloud_folder");
    std::fs::write(&target, b"existing local file").unwrap();
    assert!(
        f.download().await.is_err(),
        "an empty cloud folder must still materialize"
    );
    let folder = f.engine.get_node(f.folder).unwrap().unwrap();
    assert!(!folder.pinned);
    assert_eq!(folder.state, NodeState::Placeholder);
    assert_eq!(std::fs::read(&target).unwrap(), b"existing local file");
}

#[cfg(windows)]
#[tokio::test]
async fn folder_sync_down_uses_the_same_names_as_windows_placeholders() {
    let f = Fixture::new(vec![
        remote("reserved", "CON", "outer", true),
        remote("file-a", "data?.txt", "reserved", false),
        FakeFile {
            content: b"more".to_vec(),
            ..remote("file-b", "data_.txt", "reserved", false)
        },
    ])
    .await;
    let (summary, path) = f.download().await.unwrap();
    assert_eq!(summary.downloaded_files, 2);
    let path = path.unwrap().join("_CON");
    assert_eq!(std::fs::read(path.join("data_.txt")).unwrap(), b"data");
    assert_eq!(std::fs::read(path.join("data_ (2).txt")).unwrap(), b"more");
}

#[tokio::test]
async fn folder_download_never_replaces_a_different_local_file() {
    let f = Fixture::new(vec![remote("file", "keep.txt", "outer", false)]).await;
    let target = f.dir.join("mount/cloud_folder/keep.txt");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, b"local changes").unwrap();
    assert!(f.download().await.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"local changes");
    assert!(!f.engine.get_node(f.folder).unwrap().unwrap().pinned);
}

#[tokio::test]
async fn short_download_never_appears_as_a_completed_replica() {
    let f = Fixture::new(vec![FakeFile {
        content: b"sh".to_vec(),
        ..remote("file", "incomplete.txt", "outer", false)
    }])
    .await;
    assert!(f.download().await.is_err());
    let path = f.dir.join("mount/cloud_folder");
    assert!(!path.join("incomplete.txt").exists());
    assert_eq!(std::fs::read_dir(path).unwrap().count(), 0);
    assert!(!f.engine.get_node(f.folder).unwrap().unwrap().pinned);
}

#[cfg(unix)]
#[tokio::test]
async fn mounted_folder_never_writes_through_a_directory_link() {
    let f = Fixture::new(vec![remote("file", "payload.txt", "outer", false)]).await;
    let mount = f.dir.join("mount");
    let other = f.dir.join("other");
    std::fs::create_dir_all(&mount).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::os::unix::fs::symlink(&other, mount.join("cloud_folder")).unwrap();
    assert!(f.download().await.is_err());
    assert_eq!(std::fs::read_dir(other).unwrap().count(), 0);
}

#[tokio::test]
async fn fresh_sync_down_listing_preserves_edited_replicas_on_revision_change_and_remote_removal() {
    let f = Fixture::new(vec![
        remote("file", "edit.txt", "outer", false),
        remote("removed", "removed.txt", "outer", false),
    ])
    .await;
    let (_, folder) = f.download().await.unwrap();
    let folder = folder.unwrap();
    std::fs::write(folder.join("edit.txt"), b"local work").unwrap();
    std::fs::write(folder.join("removed.txt"), b"another local edit").unwrap();
    f.drive.add_file(FakeFile {
        head_revision_id: Some("new-remote-revision".into()),
        ..remote("file", "edit.txt", "outer", false)
    });
    f.drive.add_file(FakeFile {
        trashed: true,
        ..remote("removed", "removed.txt", "outer", false)
    });
    assert!(f.download().await.is_err());
    assert_eq!(
        std::fs::read(folder.join("edit.txt")).unwrap(),
        b"local work"
    );
    assert_eq!(
        std::fs::read(folder.join("removed.txt")).unwrap(),
        b"another local edit"
    );
}
struct CacheOnlyTestMount(std::sync::atomic::AtomicBool);

impl opendrive_sync::ReplicaMountGuard for CacheOnlyTestMount {
    fn is_active(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn owns_cloud_directory(&self, _: &std::path::Path, _: u64, _: bool) -> bool {
        panic!("a Shared with me cache download must not inspect a cloud directory")
    }
    fn hydrate_cloud_file(
        &self,
        _: &std::path::Path,
        _: u64,
        _: u64,
    ) -> opendrive_sync::Result<()> {
        panic!("a Shared with me cache download must not hydrate a placeholder")
    }
    fn register_created_file(&self, _: &std::fs::File, _: u64) {
        panic!("a Shared with me cache download must not register a placeholder")
    }
}

#[tokio::test]
async fn only_verified_same_account_shared_items_use_cache_under_an_active_mount() {
    let f = Fixture::new(vec![remote(
        "shared",
        "received.txt",
        "external-owner",
        false,
    )])
    .await;
    f.drive.mark_shared_with_me("shared");
    let shared_tree = f.engine.seed_shared_with_me_root(f.account).unwrap();
    f.engine
        .hydrate_folder(f.account, shared_tree)
        .await
        .unwrap();
    let item = f
        .engine
        .resolve_remote_path(shared_tree, "received.txt")
        .unwrap();
    assert!(f.engine.node_rel_path(f.root, item).is_none());

    let root = f.dir.join("mount");
    let cache = f.dir.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    let lease = CacheOnlyTestMount(std::sync::atomic::AtomicBool::new(true));
    let result = f
        .engine
        .sync_down_guarded(f.account, f.root, item, Some(&root), &cache, Some(&lease))
        .await;
    let (summary, path) = result.expect("verified shared content has its own cache route");
    assert_eq!(summary.downloaded_files, 1);
    let path = path.unwrap();
    assert_eq!(path.parent(), Some(cache.join("files").as_path()));
    assert_eq!(std::fs::read(&path).unwrap(), b"data");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);

    let other = Uuid::new_v4();
    let other_root = f.engine.seed_root_account(other, "other").unwrap();
    assert!(f
        .engine
        .sync_down_guarded(other, other_root, item, Some(&root), &cache, Some(&lease))
        .await
        .is_err());

    let mut entry = f.engine.get_node(item).unwrap().unwrap();
    entry.parent_id = Some(other_root as i64);
    f.engine.store().lock().upsert_node(&entry).unwrap();
    assert!(f
        .engine
        .sync_down_guarded(f.account, f.root, item, Some(&root), &cache, Some(&lease))
        .await
        .is_err());

    entry.parent_id = Some(shared_tree as i64);
    f.engine.store().lock().upsert_node(&entry).unwrap();
    lease.0.store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(f
        .engine
        .sync_down_guarded(f.account, f.root, item, Some(&root), &cache, Some(&lease))
        .await
        .is_err());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(cache.join("files")).unwrap().count(), 1);
    assert_eq!(std::fs::read(path).unwrap(), b"data");
}

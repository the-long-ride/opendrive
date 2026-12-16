//! Sync-down boundaries: a stale mount, changed path or competing writer must not
//! turn a failed download into a pinned replica. Fixtures never contact Drive.
use crate::{NodeId, ReplicaMountGuard, SyncEngine};
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::{NodeState, Store};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

mod placeholder;

struct Fixture {
    tmp: tempfile::TempDir,
    engine: SyncEngine,
    account: Uuid,
    root: NodeId,
    file: NodeId,
    server: tokio::task::JoinHandle<()>,
}

impl Fixture {
    async fn new(bytes: &[u8]) -> Self {
        let drive = Arc::new(FakeDrive::new());
        drive.add_file(FakeFile {
            id: "report".into(),
            name: "report.txt".into(),
            mime_type: "text/plain".into(),
            size: bytes.len() as u64,
            parents: vec!["root".into()],
            content: bytes.to_vec(),
            ..Default::default()
        });
        let (addr, server) = FakeDriveServer::start(drive).await;
        let account = Uuid::new_v4();
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        engine.set_drive_client(
            account,
            DriveClient::with_base_urls(
                "fake".into(),
                format!("http://{addr}/drive/v3"),
                format!("http://{addr}/upload/drive/v3"),
            ),
        );
        let root = engine.seed_root_account(account, "Drive").unwrap();
        engine.hydrate_folder(account, root).await.unwrap();
        let file = engine.resolve_remote_path(root, "report.txt").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("mount")).unwrap();
        Self {
            tmp,
            engine,
            account,
            root,
            file,
            server,
        }
    }

    fn mount(&self) -> PathBuf {
        self.tmp.path().join("mount")
    }
    fn cache(&self) -> PathBuf {
        self.tmp.path().join("cache")
    }
    fn assert_uncommitted(&self) {
        let n = self.engine.get_node(self.file).unwrap().unwrap();
        assert!(!n.pinned);
        let cached = self.engine.store().lock().get_cache_path(n.id).unwrap();
        assert!(cached.is_none());
        assert!(!staging_exists(&self.mount()));
    }

    async fn download(&self, lease: &dyn ReplicaMountGuard) -> crate::Result<Option<PathBuf>> {
        self.engine
            .sync_down_guarded(
                self.account,
                self.root,
                self.file,
                Some(&self.mount()),
                &self.cache(),
                Some(lease),
            )
            .await
            .map(|(_, path)| path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn staging_exists(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".opendrive-")
    })
}

struct Lease<F>(F, AtomicUsize);

impl<F: Fn() -> bool + Sync> ReplicaMountGuard for Lease<F> {
    fn is_active(&self) -> bool {
        (self.0)()
    }
    fn owns_cloud_directory(&self, _: &Path, _: NodeId, _: bool) -> bool {
        false
    }
    fn hydrate_cloud_file(&self, _: &Path, _: NodeId, _: u64) -> crate::Result<()> {
        panic!("ordinary file must not be hydrated as a placeholder");
    }
    fn register_created_file(&self, file: &fs::File, _: NodeId) {
        assert_eq!(file.metadata().unwrap().len(), 4);
        self.1.fetch_add(1, Ordering::Relaxed);
    }
}

#[tokio::test]
async fn verified_existing_replica_is_reused_but_modified_bytes_are_never_replaced() {
    let f = Fixture::new(b"data").await;
    let lease = Lease(|| true, AtomicUsize::new(0));
    let path = f.download(&lease).await.unwrap().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"data");
    assert_eq!(f.download(&lease).await.unwrap().unwrap(), path);
    fs::write(&path, b"edited").unwrap();
    assert!(f.download(&lease).await.is_err());
    assert_eq!(fs::read(path).unwrap(), b"edited");
    assert_eq!(lease.1.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn mount_loss_while_staged_never_commits_or_pins() {
    let f = Fixture::new(b"data").await;
    let lease = Lease(|| !staging_exists(&f.mount()), AtomicUsize::new(0));
    let error = f.download(&lease).await.unwrap_err();
    assert!(error.to_string().contains("mount is no longer available"));
    assert_eq!(lease.1.load(Ordering::Relaxed), 0);
    assert!(!f.mount().join("report.txt").exists());
    f.assert_uncommitted();
}

#[tokio::test]
async fn path_change_while_staged_does_not_commit_to_old_or_new_name() {
    let f = Fixture::new(b"data").await;
    let changed = AtomicBool::new(false);
    let lease = Lease(
        || {
            if staging_exists(&f.mount()) && !changed.swap(true, Ordering::Relaxed) {
                let mut n = f.engine.get_node(f.file).unwrap().unwrap();
                n.display_name = "renamed.txt".into();
                f.engine.store().lock().upsert_node(&n).unwrap();
            }
            true
        },
        AtomicUsize::new(0),
    );
    let error = f.download(&lease).await.unwrap_err();
    assert!(error.to_string().contains("no verified path"));
    assert!(changed.load(Ordering::Relaxed));
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    f.assert_uncommitted();
}

#[tokio::test]
async fn a_competing_writer_wins_even_after_staging_starts() {
    let f = Fixture::new(b"data").await;
    let target = f.mount().join("report.txt");
    let lease = Lease(
        || {
            if staging_exists(&f.mount()) && !target.exists() {
                fs::write(&target, b"independent local work").unwrap();
            }
            true
        },
        AtomicUsize::new(0),
    );
    let error = f.download(&lease).await.unwrap_err();
    assert!(error
        .to_string()
        .contains("commit download without replacing"));
    assert_eq!(fs::read(&target).unwrap(), b"independent local work");
    assert_eq!(lease.1.load(Ordering::Relaxed), 0);
    f.assert_uncommitted();
}

#[tokio::test]
async fn local_changes_and_missing_mounts_do_not_fall_back_to_the_cache() {
    let f = Fixture::new(b"data").await;
    let lease = Lease(|| true, AtomicUsize::new(0));
    assert!(f
        .engine
        .sync_down_guarded(f.account, f.root, f.file, None, &f.cache(), Some(&lease))
        .await
        .is_err());
    for state in [NodeState::Dirty, NodeState::Conflict] {
        f.engine
            .store()
            .lock()
            .update_node_state(f.file as i64, state.clone(), None)
            .unwrap();
        let error = f.download(&lease).await.unwrap_err();
        assert!(error.to_string().contains("Local changes are pending"));
        assert_eq!(f.engine.get_node(f.file).unwrap().unwrap().state, state);
    }
    f.assert_uncommitted();
    assert!(!f.cache().exists());
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
}

#[tokio::test]
async fn blocked_root_or_private_cache_reports_which_boundary_failed() {
    let f = Fixture::new(b"data").await;
    let file = f.tmp.path().join("blocked");
    fs::write(&file, b"keep").unwrap();
    for (root, cache, step) in [
        (Some(file.as_path()), f.cache(), "prepare replica root"),
        (None, file.clone(), "prepare download cache"),
    ] {
        let error = f
            .engine
            .sync_down_node(f.account, f.root, f.file, root, &cache)
            .await
            .unwrap_err();
        assert!(error.to_string().contains(step));
    }
    assert_eq!(fs::read(file).unwrap(), b"keep");
    f.assert_uncommitted();
}

#[cfg(unix)]
#[tokio::test]
async fn cache_files_symlink_is_rejected_before_creating_any_replica() {
    let f = Fixture::new(b"data").await;
    fs::create_dir(f.cache()).unwrap();
    std::os::unix::fs::symlink(f.mount(), f.cache().join("files")).unwrap();
    let err = f
        .engine
        .sync_down_node(f.account, f.root, f.file, None, &f.cache())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not a regular directory"));
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    f.assert_uncommitted();
}

#[cfg(unix)]
#[tokio::test]
async fn unusable_target_component_never_reaches_the_write_stage() {
    let f = Fixture::new(b"data").await;
    let mut file = f.engine.get_node(f.file).unwrap().unwrap();
    file.display_name = "x".repeat(4096);
    f.engine.store().lock().upsert_node(&file).unwrap();
    let error = f
        .download(&Lease(|| true, AtomicUsize::new(0)))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("inspect download destination"));
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    f.assert_uncommitted();
}

#[tokio::test]
async fn empty_file_can_be_cached_and_reopened_without_mounted_registration() {
    let f = Fixture::new(b"").await;
    let mut file = f.engine.get_node(f.file).unwrap().unwrap();
    file.parent_id = Some(f.engine.seed_shared_with_me_root(f.account).unwrap() as i64);
    f.engine.store().lock().upsert_node(&file).unwrap();
    let guard = Lease(|| true, AtomicUsize::new(0));
    let path = f.download(&guard).await.unwrap().unwrap();
    let expected = f
        .engine
        .verified_shared_cache_file(f.account, f.file, &f.cache(), &f.mount())
        .unwrap();
    assert_eq!(path, expected);
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    assert_eq!(f.download(&guard).await.unwrap(), Some(path));
    assert_eq!(guard.1.load(Ordering::Relaxed), 0);
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
}

#[tokio::test]
async fn staging_write_failure_returns_io_without_recording_a_replica() {
    let f = Fixture::new(b"data").await;
    let existing = f.tmp.path().join("existing");
    fs::write(&existing, b"keep").unwrap();
    let mut file = fs::File::open(&existing).unwrap();
    let result = f
        .engine
        .write_node_chunks_to_tmp(f.file, 4, &mut file)
        .await;
    assert!(matches!(result, Err(crate::SyncError::Io(_))));
    assert_eq!(fs::read(existing).unwrap(), b"keep");
    f.assert_uncommitted();
}

//! End-to-end failures at the sync-down publication boundary.
use super::*;
use crate::{ExplorerSyncStatus, SyncError};

#[tokio::test]
async fn denied_media_download_keeps_existing_cache_and_rolls_back_staging() {
    let f = Fixture::new(b"data").await;
    let detached = f.tmp.path().join("detached");
    fs::write(&detached, b"private cache").unwrap();
    f.engine
        .store()
        .lock()
        .set_cache_entry(f.file as i64, &detached.to_string_lossy(), 13, false)
        .unwrap();

    f.drive.set_forced_error(Some(403));
    let guard = Lease(|| true, AtomicUsize::new(0));
    assert!(matches!(f.download(&guard).await, Err(SyncError::Io(_))));
    assert_eq!(
        f.cache_path().as_deref(),
        Some(detached.to_string_lossy().as_ref())
    );
    assert_eq!(fs::read(&detached).unwrap(), b"private cache");
    assert!(!f.engine.get_node(f.file).unwrap().unwrap().pinned);
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    assert_eq!(guard.1.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn incomplete_root_listing_preserves_an_existing_replica_and_index() {
    let f = Fixture::new(b"data").await;
    let guard = Lease(|| true, AtomicUsize::new(0));
    let path = f.download(&guard).await.unwrap().unwrap();
    let before = f.cache_path();
    // The primary listing completes, but the supplementary top-level listing
    // fails. It must not be mistaken for an authoritative empty root.
    f.drive.push_error(200);
    f.drive.push_error(404);
    let error = f
        .engine
        .sync_down_guarded(
            f.account,
            f.root,
            f.root,
            Some(&f.mount()),
            &f.cache(),
            Some(&guard),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, SyncError::Other(ref text) if *text == opendrive_drive::DriveError::NotFound.to_string())
    );
    assert_eq!(f.cache_path(), before);

    // An ordinary refresh can tolerate an incomplete listing, but it also
    // must not remove the previously indexed replica.
    f.drive.push_error(200);
    f.drive.push_error(404);
    f.engine.hydrate_folder(f.account, f.root).await.unwrap();
    assert_eq!(f.cache_path(), before);
    assert_eq!(fs::read(path).unwrap(), b"data");
    assert!(!f.engine.get_node(f.root).unwrap().unwrap().pinned);
    assert!(!f.engine.get_node(f.file).unwrap().unwrap().trashed);
}

#[tokio::test]
async fn selection_moving_to_shared_storage_while_staged_never_commits() {
    let f = Fixture::new(b"data").await;
    let shared = f.engine.seed_shared_with_me_root(f.account).unwrap();
    let changed = AtomicBool::new(false);
    let guard = Lease(
        || {
            if staging_exists(&f.mount()) && !changed.swap(true, Ordering::Relaxed) {
                let mut file = f.engine.get_node(f.file).unwrap().unwrap();
                file.parent_id = Some(shared as i64);
                f.engine.store().lock().upsert_node(&file).unwrap();
            }
            true
        },
        AtomicUsize::new(0),
    );
    let error = f.download(&guard).await.unwrap_err();
    assert!(error.to_string().contains("no verified path"));
    assert!(changed.load(Ordering::Relaxed));
    assert!(!f.cache().exists());
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    f.assert_uncommitted();
}

#[tokio::test]
async fn sync_down_skips_native_documents_and_unresolved_shortcuts() {
    let f = Fixture::new(b"data").await;
    let mut node = f.engine.get_node(f.file).unwrap().unwrap();
    f.drive.set_forced_error(Some(403));
    for kind in ["native_doc", "shortcut"] {
        node.kind = kind.into();
        f.engine.store().lock().upsert_node(&node).unwrap();
        let guard = Lease(|| true, AtomicUsize::new(0));
        assert_eq!(f.download(&guard).await.unwrap(), None);
        assert_eq!(guard.1.load(Ordering::Relaxed), 0);
    }
    assert_eq!(fs::read_dir(f.mount()).unwrap().count(), 0);
    assert_eq!(
        f.engine.compute_sync_status(&node),
        ExplorerSyncStatus::Cloud
    );
    f.assert_uncommitted();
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

#[cfg(unix)]
#[tokio::test]
async fn replaced_parent_cannot_receive_a_staged_download() {
    let f = Fixture::new(b"data").await;
    let root = f.engine.get_node(f.root).unwrap().unwrap();
    let mut folder = root.clone();
    folder.id = f.engine.store().lock().reserve_node_id().unwrap();
    folder.parent_id = Some(root.id);
    folder.name = "folder".into();
    folder.display_name = folder.name.clone();
    folder.drive_id = "cached-folder".into();
    f.engine.store().lock().upsert_node(&folder).unwrap();
    let parent = f.mount().join("folder");
    fs::create_dir(&parent).unwrap();
    let mut file = f.engine.get_node(f.file).unwrap().unwrap();
    file.parent_id = Some(folder.id);
    f.engine.store().lock().upsert_node(&file).unwrap();
    let moved = f.tmp.path().join("parent-moved");
    let replaced = AtomicBool::new(false);
    let guard = Lease(
        || {
            if !replaced.load(Ordering::Relaxed) && staging_exists(&parent) {
                fs::rename(&parent, &moved).unwrap();
                fs::write(&parent, b"keep").unwrap();
                replaced.store(true, Ordering::Relaxed);
            }
            true
        },
        AtomicUsize::new(0),
    );
    let error = f.download(&guard).await.unwrap_err();
    assert!(error.to_string().contains("not a verified local directory"));
    assert!(replaced.load(Ordering::Relaxed));
    assert_eq!(fs::read(&parent).unwrap(), b"keep");
    assert!(!moved.join("report.txt").exists());
    assert!(!f.cache().exists());
    assert_eq!(guard.1.load(Ordering::Relaxed), 0);
    f.assert_uncommitted();
}

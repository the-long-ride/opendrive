//! Exercise rejected Explorer and CLI operations without changing cloud or local state.

mod common_auth_helpers;
mod support;

use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::cli::dispatch_bridge;
use opendrive_app::runtime::explorer_collaboration::InviteRecipients;
use opendrive_app::runtime::explorer_trash::TrashMutation;
use opendrive_app::runtime::mount_manager::MountManager;
use opendrive_core::Settings;
use opendrive_drive::ShareRole;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer};
use opendrive_sync::NodeId;
use std::sync::Arc;
use uuid::Uuid;

struct Fixture {
    bridge: Bridge,
    drive: Arc<FakeDrive>,
    account: Uuid,
    root: NodeId,
    file: NodeId,
    folder: NodeId,
    _runtime: tokio::runtime::Runtime,
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let drive = support::seed_drive(
            &[
                ("f1", "Note.txt", "text/plain", "root", b"contents"),
                (
                    "d1",
                    "Docs",
                    "application/vnd.google-apps.folder",
                    "root",
                    b"",
                ),
            ],
            0,
            1024,
        );
        let (addr, _) = runtime.block_on(FakeDriveServer::start(Arc::clone(&drive)));
        let (bridge, _) = Bridge::new(Settings::default());
        let bridge = bridge.with_data_dir(dir.path().to_path_buf());
        let account = support::add_acct(&bridge, bridge.engine(), "Work", addr, 0, 1024);
        let (root, entries) = bridge.explorer_list(account, None, true).unwrap();
        let file = entries.iter().find(|e| e.name == "Note.txt").unwrap().id;
        let folder = entries.iter().find(|e| e.name == "Docs").unwrap().id;
        Self {
            bridge,
            drive,
            account,
            root,
            file,
            folder,
            _runtime: runtime,
            dir,
        }
    }

    fn reject_cli(&self, command: &str, args: &[&str]) {
        assert!(
            dispatch_bridge(
                command,
                args.iter().map(|arg| (*arg).to_owned()),
                &self.bridge,
            )
            .is_err(),
            "{command} {args:?}"
        );
    }
}

#[test]
fn remote_failures_propagate_without_mutating_the_cached_listing() {
    let f = Fixture::new();
    let b = &f.bridge;
    let (a, root, file, folder) = (f.account, f.root, f.file, f.folder);
    let source = f.dir.path().join("upload.txt");
    std::fs::write(&source, b"upload").unwrap();
    let source_dir = f.dir.path().join("upload-folder");
    std::fs::create_dir(&source_dir).unwrap();
    f.drive.set_forced_error(Some(403));
    assert!(b.explorer_list(a, Some(root), true).is_err());
    assert!(b.explorer_delete_item(a, file).is_err());
    assert!(b.explorer_rename_item(a, file, "Renamed.txt").is_err());
    assert!(b.explorer_move_item(a, file, folder).is_err());
    assert!(b.explorer_copy_item(a, file, folder).is_err());
    assert!(b.explorer_copy_item(a, folder, root).is_err());
    assert!(b
        .explorer_sync_up(a, root, std::slice::from_ref(&source))
        .is_err());
    assert!(b.explorer_sync_up(a, root, &[source_dir]).is_err());
    assert!(b.explorer_sync_down(a, file).is_err());
    assert!(b.explorer_open_item(a, file, true).is_err());
    assert!(b.explorer_file_details(a, file).is_err());
    assert!(b.explorer_revisions(a, file, None).is_err());
    assert!(b.explorer_stream_url(a, file).is_err());
    assert!(b.explorer_trash(a, None, None).is_err());
    assert!(b
        .change_explorer_trash(a, "f1", TrashMutation::Restore)
        .is_err());
    assert!(b
        .change_explorer_trash(a, "f1", TrashMutation::DeletePermanently)
        .is_err());
    let recipients = InviteRecipients::parse("reader@example.test").unwrap();
    assert!(b
        .explorer_invite(a, file, &recipients, ShareRole::Viewer)
        .is_err());

    for (command, args) in [
        ("rename", vec!["Work", "Note.txt", "Renamed.txt"]),
        ("rm", vec!["Work", "Note.txt"]),
        ("cp", vec!["Work", "Note.txt", "Docs"]),
        ("mv", vec!["Work", "Note.txt", "Docs"]),
        ("sync-down", vec!["Work", "Note.txt"]),
        ("sync-up", vec!["Work", source.to_str().unwrap()]),
        ("open-item", vec!["--dry-run", "Work", "Note.txt"]),
    ] {
        f.reject_cli(command, &args);
    }
    f.drive.set_forced_error(None);
    let remote = f.drive.list_children("root");
    assert_eq!(remote.len(), 2);
    assert!(remote.iter().any(|item| item.name == "Note.txt"));
    let cached = b.explorer_local_entries(root).unwrap();
    assert!(cached
        .iter()
        .any(|item| item.id == file && item.name == "Note.txt"));
    assert!(!cached.iter().any(|item| item.name == "Renamed.txt"));
    assert_eq!(std::fs::read(&source).unwrap(), b"upload");
}

#[test]
fn invalid_account_and_node_arguments_are_rejected_before_cloud_operations() {
    let f = Fixture::new();
    let b = &f.bridge;
    let (a, root, file, folder) = (f.account, f.root, f.file, f.folder);
    let missing = 999_999;
    let unknown = Uuid::new_v4();
    for (command, args) in [
        ("explore", vec!["unknown"]),
        ("sync-down", vec!["unknown", "Note.txt"]),
        ("sync-up", vec!["unknown", "missing"]),
        ("sync-clear", vec!["unknown", "Note.txt"]),
        ("open-item", vec!["--dry-run", "unknown", "Note.txt"]),
        ("stream", vec!["unknown", "Note.txt"]),
        ("rename", vec!["unknown", "Note.txt", "new"]),
        ("rm", vec!["unknown", "Note.txt"]),
        ("cp", vec!["unknown", "Note.txt"]),
        ("mv", vec!["unknown", "Note.txt", "Docs"]),
        ("explore", vec!["Work", "missing"]),
        ("sync-down", vec!["Work", "missing"]),
        ("sync-up", vec!["Work", "missing", "missing"]),
        ("sync-clear", vec!["Work", "missing"]),
        ("open-item", vec!["--dry-run", "Work", "missing"]),
        ("stream", vec!["Work", "missing"]),
        ("rename", vec!["Work", "missing", "new"]),
        ("rm", vec!["Work", "missing"]),
        ("cp", vec!["Work", "missing"]),
        ("cp", vec!["Work", "Note.txt", "missing"]),
        ("mv", vec!["Work", "missing", "Docs"]),
        ("mv", vec!["Work", "Note.txt", "missing"]),
        ("stream", vec!["Work", "Docs"]),
        ("open-item", vec!["--dry-run", "Work", "Docs"]),
    ] {
        f.reject_cli(command, &args);
    }

    assert!(b.explorer_list(a, Some(missing), true).is_err());
    assert!(b.explorer_sync_down(a, missing).is_err());
    assert!(b.explorer_sync_up_node(a, missing).is_err());
    assert!(b.explorer_sync_up_and_clear(a, missing).is_err());
    assert!(b.explorer_stream_url(a, missing).is_err());
    assert!(b.explorer_open_item(unknown, file, true).is_err());
    assert!(b.explorer_delete_item(a, root).is_err());
    assert!(b.explorer_delete_item(a, missing).is_err());
    for name in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
        assert!(b.explorer_rename_item(a, file, name).is_err());
    }
    assert!(b.explorer_move_item(a, folder, folder).is_err());
    assert!(b.explorer_copy_item(a, folder, folder).is_err());
    assert!(b.explorer_move_item(a, folder, file).is_err());
    assert!(b.explorer_copy_item(a, folder, file).is_err());
    assert!(b.explorer_move_item(a, file, missing).is_err());
    assert!(b.explorer_copy_item(a, file, missing).is_err());
    assert!(b.explorer_file_details(unknown, file).is_err());
    assert!(b.explorer_revisions(a, folder, None).is_err());
    assert!(b.explorer_file_details(a, root).is_err());
    assert!(b.explorer_file_details(a, missing).is_err());
    assert_eq!(f.drive.list_children("root").len(), 2);
}

#[test]
fn failed_download_cannot_leave_a_partial_replica() {
    let f = Fixture::new();
    let cache = f.dir.path().join("files");
    std::fs::write(&cache, b"blocker").unwrap();
    assert!(f.bridge.explorer_sync_down(f.account, f.file).is_err());
    assert_eq!(std::fs::read(&cache).unwrap(), b"blocker");
    std::fs::remove_file(&cache).unwrap();
    std::fs::create_dir(&cache).unwrap();
    let destination = cache.join(format!("{}-Note.txt", f.file));
    std::fs::create_dir(&destination).unwrap();
    assert!(f.bridge.explorer_sync_down(f.account, f.file).is_err());
    assert!(destination.is_dir());
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    assert!(f
        .bridge
        .engine()
        .store()
        .lock()
        .get_cache_path(f.file as i64)
        .unwrap()
        .is_none());
}

#[test]
fn disappearing_mount_is_not_recreated_or_replaced_with_a_cache_download() {
    let f = Fixture::new();
    let root = f.dir.path().join("mounted");
    let account_root = root.join("Work");
    std::fs::create_dir_all(&account_root).unwrap();
    let b = f
        .bridge
        .clone()
        .with_mount_manager(Arc::new(MountManager::new_null().with_mount_root(root)));
    b.mounts()
        .sync_now(&b.controller_handle(), b.engine(), b.secrets())
        .unwrap();
    let (_, downloaded) = b.explorer_sync_down(f.account, f.folder).unwrap();
    assert_eq!(downloaded, Some(account_root.join("Docs")));
    std::fs::rename(&account_root, f.dir.path().join("detached")).unwrap();

    let error = b.explorer_sync_down(f.account, f.file).unwrap_err();
    assert!(
        error.contains("Drive mount is no longer available"),
        "{error}"
    );
    assert!(!account_root.exists());
    assert!(b
        .engine()
        .store()
        .lock()
        .get_cache_path(f.file as i64)
        .unwrap()
        .is_none());
}

#[test]
fn disconnected_account_operations_fail_without_attempting_to_launch_an_app() {
    let f = Fixture::new();
    let b = &f.bridge;
    let account = b
        .add_account(
            "Disconnected".into(),
            "disconnected@example.test".into(),
            "Disconnected".into(),
            false,
        )
        .unwrap()
        .accounts
        .into_iter()
        .find(|account| account.nickname == "Disconnected")
        .unwrap()
        .id;
    let root = b.explorer_root_node(account).unwrap();
    assert!(b.explorer_list(account, None, true).is_err());
    assert!(b.explorer_sync_up(account, root, &[]).is_err());
    assert!(b.explorer_sync_up_node(account, root).is_err());
    assert!(b.explorer_sync_up_and_clear(account, root).is_err());
    assert!(b.explorer_sync_down(account, root).is_err());
    assert!(b.explorer_stream_url(account, root).is_err());
    assert!(b.explorer_delete_item(account, root).is_err());
    assert!(b.explorer_rename_item(account, root, "new").is_err());
    assert!(b.explorer_copy_item(account, root, root).is_err());
    assert!(b.explorer_move_item(account, root, root).is_err());
    assert!(b.explorer_trash(account, None, None).is_err());
    assert!(b
        .change_explorer_trash(account, "missing", TrashMutation::Restore)
        .is_err());
    f.reject_cli("explore", &["Disconnected"]);
    f.reject_cli("explore", &["Disconnected", "missing"]);
    assert!(b
        .explorer_sync_up(f.account, f.root, &[f.dir.path().join("missing")])
        .is_err());
}

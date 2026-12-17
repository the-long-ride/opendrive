//! Verify Open/Sync Down for real Shared with me entries while My Drive is mounted.

mod common_auth_helpers;
mod support;

use opendrive_app::runtime::bridge::Bridge;
use opendrive_app::runtime::mount_manager::MountManager;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::NodeState;
use std::path::Path;
use std::sync::Arc;

#[test]
fn shared_open_and_sync_use_private_cache_and_reject_wrong_account_or_ancestry() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mount = dir.path().join("mounted");
    let my_drive = mount.join("Owner");
    std::fs::create_dir_all(&my_drive).unwrap();
    std::fs::create_dir_all(mount.join("Other")).unwrap();
    let drive = support::seed_drive(
        &[
            (
                "received",
                "received.txt",
                "text/plain",
                "external-owner",
                b"shared data",
            ),
            (
                "shared-clip",
                "clip.mp4",
                "video/mp4",
                "external-owner",
                b"video fixture",
            ),
        ],
        0,
        1024,
    );
    drive.mark_shared_with_me("received");
    drive.mark_shared_with_me("shared-clip");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (addr, worker) = runtime.block_on(FakeDriveServer::start(drive));
    let (bridge, _) = Bridge::new(Settings::default());
    let bridge = bridge
        .with_data_dir(data.clone())
        .with_mount_manager(Arc::new(MountManager::new_null().with_mount_root(mount)));
    let owner = support::add_acct(&bridge, bridge.engine(), "Owner", addr, 0, 1024);
    let other = support::add_acct(&bridge, bridge.engine(), "Other", addr, 0, 1024);
    support::sync_test_mounts(&bridge);
    assert!(bridge.mounts().is_account_mounted(owner));
    assert!(bridge.mounts().is_account_mounted(other));

    let shared = bridge.explorer_shared_with_me_node(owner).unwrap();
    let (_, entries) = bridge.explorer_list(owner, Some(shared), true).unwrap();
    let node = entries
        .iter()
        .find(|e| e.name == "received.txt")
        .unwrap()
        .id;
    let opened = bridge.explorer_open_item(owner, node, true).unwrap();
    assert!(!opened.is_stream_url);
    let output = Path::new(&opened.target);
    assert_eq!(output.parent(), Some(data.join("files").as_path()));
    assert_eq!(std::fs::read(output).unwrap(), b"shared data");
    let (_, path) = bridge.explorer_sync_down(owner, node).unwrap();
    assert_eq!(path.as_deref(), Some(output));
    assert_eq!(std::fs::read_dir(&my_drive).unwrap().count(), 0);

    let clip = entries.iter().find(|e| e.name == "clip.mp4").unwrap().id;
    let (_, clip_path) = bridge.explorer_sync_down(owner, clip).unwrap();
    let clip_open = bridge.explorer_open_item(owner, clip, true).unwrap();
    assert!(!clip_open.is_stream_url);
    assert_eq!(clip_path.as_deref(), Some(Path::new(&clip_open.target)));

    std::fs::write(output, b"").unwrap();
    bridge
        .engine()
        .store()
        .lock()
        .update_node_state(node as i64, NodeState::Dirty, None)
        .unwrap();
    let unsynced = bridge.explorer_open_item(owner, node, true).unwrap();
    assert_eq!(unsynced.target, opened.target);
    assert!(std::fs::read(&unsynced.target).unwrap().is_empty());

    let stray = dir.path().join("not-the-private-replica.txt");
    std::fs::write(&stray, b"not the selected file").unwrap();
    bridge
        .engine()
        .store()
        .lock()
        .set_cache_entry(node as i64, &stray.to_string_lossy(), 21, false)
        .unwrap();
    assert!(bridge.explorer_open_item(owner, node, true).is_err());
    bridge
        .engine()
        .store()
        .lock()
        .set_cache_entry(node as i64, &opened.target, 0, true)
        .unwrap();

    assert!(bridge.explorer_open_item(other, node, true).is_err());
    assert!(bridge.explorer_sync_down(other, node).is_err());

    let foreign_root = bridge.explorer_root_node(other).unwrap();
    let mut entry = bridge.engine().get_node(node).unwrap().unwrap();
    entry.parent_id = Some(foreign_root as i64);
    bridge.engine().store().lock().upsert_node(&entry).unwrap();
    assert!(bridge.explorer_open_item(owner, node, true).is_err());
    assert!(bridge.explorer_sync_down(owner, node).is_err());
    assert!(std::fs::read(output).unwrap().is_empty());
    assert_eq!(std::fs::read_dir(&my_drive).unwrap().count(), 0);
    worker.abort();
}

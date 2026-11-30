//! Account scoping and cloud navigation through the Favorites bridge.

#[path = "support/favorite_ancestry.rs"]
mod favorite_ancestry;

use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::NodeState;
use std::sync::Arc;
use uuid::Uuid;

fn add_account(bridge: &Bridge, name: &str, read_only: bool) -> Uuid {
    bridge
        .add_account(
            name.into(),
            format!("{name}@example.com"),
            name.into(),
            read_only,
        )
        .unwrap()
        .accounts
        .into_iter()
        .find(|account| account.nickname == name)
        .unwrap()
        .id
}

#[test]
fn favorites_mutations_are_local_and_account_scoped() {
    let (bridge, _) = Bridge::new(Settings::default());
    let reader = add_account(&bridge, "reader", true);
    let writer = add_account(&bridge, "writer", false);
    let parent = bridge
        .explorer_create_favorite_folder(reader, None, "Work")
        .unwrap();
    let child = bridge
        .explorer_create_favorite_folder(reader, Some(parent), "Drafts")
        .unwrap();
    assert!(bridge.explorer_favorites(writer).unwrap().is_empty());
    assert!(bridge
        .explorer_rename_favorite(writer, child, "Renamed")
        .is_err());
    assert!(bridge.explorer_remove_favorite(writer, child).is_err());
    assert!(bridge
        .explorer_move_favorite(reader, parent, Some(child))
        .is_err());
    assert!(bridge.explorer_resolve_favorite(reader, child).is_err());
    assert!(bridge.explorer_favorites(Uuid::new_v4()).is_err());

    bridge
        .explorer_rename_favorite(reader, child, "Renamed")
        .unwrap();
    bridge.explorer_move_favorite(reader, child, None).unwrap();
    bridge.explorer_remove_favorite(reader, parent).unwrap();
    let favorites = bridge.explorer_favorites(reader).unwrap();
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].id, child);
    assert_eq!(favorites[0].name, "Renamed");
    assert_eq!(favorites[0].parent_id, None);
}

#[test]
fn an_unauthenticated_account_resolves_only_live_cached_favorite_targets() {
    let (bridge, _) = Bridge::new(Settings::default());
    let account = add_account(&bridge, "offline", false);
    let root = bridge.explorer_root_node(account).unwrap();
    let engine = bridge.engine();
    let mut node = engine.get_node(root).unwrap().unwrap();
    node.id = engine.store().lock().reserve_node_id().unwrap();
    node.drive_id = "offline-folder".into();
    node.parent_id = Some(root as i64);
    node.name = "Offline folder".into();
    node.display_name.clear();
    node.state = NodeState::Placeholder;
    engine.store().lock().upsert_node(&node).unwrap();
    let favorite = bridge
        .explorer_add_favorite(account, None, node.id as u64, "Saved offline")
        .unwrap();
    assert!(engine.drive_client_for(account).is_err());
    let entry = bridge.explorer_resolve_favorite(account, favorite).unwrap();
    assert_eq!(entry.name, "Offline folder");
    assert_eq!(entry.id, node.id as u64);

    node.trashed = true;
    engine.store().lock().upsert_node(&node).unwrap();
    assert!(bridge.explorer_resolve_favorite(account, favorite).is_err());
    assert_eq!(bridge.explorer_favorites(account).unwrap()[0].id, favorite);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_favorite_resolves_the_same_drive_target_after_index_changes() {
    let (bridge, _) = Bridge::new(Settings::default());
    let reader = add_account(&bridge, "reader", true);
    let writer = add_account(&bridge, "writer", false);
    let drive = Arc::new(FakeDrive::new());
    drive.set_root_real_id("drive-root");
    for (id, name, mime, parent) in [
        (
            "project",
            "Project",
            "application/vnd.google-apps.folder",
            "drive-root",
        ),
        (
            "drafts",
            "Drafts",
            "application/vnd.google-apps.folder",
            "project",
        ),
        (
            "doc",
            "Brief",
            "application/vnd.google-apps.document",
            "drafts",
        ),
        (
            "shared",
            "Shared project",
            "application/vnd.google-apps.folder",
            "inaccessible-parent",
        ),
    ] {
        drive.add_file(FakeFile {
            id: id.into(),
            name: name.into(),
            mime_type: mime.into(),
            parents: vec![parent.into()],
            ..Default::default()
        });
    }
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    bridge.engine().set_drive_client(
        reader,
        DriveClient::with_base_urls(
            "fake".into(),
            format!("http://{addr}/drive/v3"),
            format!("http://{addr}/upload/drive/v3"),
        ),
    );

    let root = bridge.explorer_root_node(reader).unwrap();
    let folder = bridge
        .engine()
        .store()
        .lock()
        .create_favorite(reader, None, "Saved Drafts", Some("drafts"))
        .unwrap();
    let drafts = bridge.explorer_resolve_favorite(reader, folder).unwrap();
    assert_eq!(drafts.drive_id, "drafts");
    assert!(drafts.is_folder);
    let path = bridge
        .explorer_favorite_breadcrumbs(reader, drafts.id)
        .unwrap();
    assert_eq!(path[0], (root, "My Drive".into()));
    assert_eq!(
        path.iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["My Drive", "Project", "Drafts"]
    );
    assert!(bridge
        .explorer_favorite_breadcrumbs(writer, drafts.id)
        .is_err());
    assert!(bridge
        .explorer_add_favorite(writer, None, drafts.id, "Foreign")
        .is_err());
    assert!(bridge
        .explorer_add_favorite(reader, None, root, "Virtual root")
        .is_err());

    let shared = bridge
        .engine()
        .store()
        .lock()
        .create_favorite(reader, None, "Shared shortcut", Some("shared"))
        .unwrap();
    let shared_folder = bridge.explorer_resolve_favorite(reader, shared).unwrap();
    let shared_path = bridge
        .explorer_favorite_breadcrumbs(reader, shared_folder.id)
        .unwrap();
    assert_eq!(
        shared_path,
        [
            (
                bridge.explorer_shared_with_me_node(reader).unwrap(),
                "Shared with me".into()
            ),
            (shared_folder.id, "Shared project".into())
        ]
    );

    let (_, files) = bridge.explorer_list(reader, Some(drafts.id), true).unwrap();
    let original = files.iter().find(|entry| entry.drive_id == "doc").unwrap();
    let favorite = bridge
        .explorer_add_favorite(reader, None, original.id, "Saved brief")
        .unwrap();
    assert!(bridge.explorer_resolve_favorite(writer, favorite).is_err());
    assert_eq!(
        bridge
            .explorer_resolve_favorite(reader, favorite)
            .unwrap()
            .id,
        original.id
    );

    let mut outdated = bridge.engine().get_node(original.id).unwrap().unwrap();
    outdated.drive_id = "another-document".into();
    bridge
        .engine()
        .store()
        .lock()
        .upsert_node(&outdated)
        .unwrap();
    drive
        .update_metadata("doc", Some("Renamed brief"), None, None)
        .unwrap();
    let renamed = bridge.explorer_resolve_favorite(reader, favorite).unwrap();
    assert_ne!(renamed.id, original.id);
    assert_eq!(renamed.name, "Renamed brief");
    assert!(bridge
        .explorer_open_item(reader, renamed.id, true)
        .unwrap()
        .target
        .ends_with("id=doc"));

    assert!(drive.trash("doc"));
    assert!(bridge.explorer_resolve_favorite(reader, favorite).is_err());
    assert!(bridge
        .explorer_favorites(reader)
        .unwrap()
        .iter()
        .any(|item| item.id == favorite));
    drive.set_forced_error(Some(500));
    assert_eq!(
        bridge.explorer_resolve_favorite(reader, folder).unwrap().id,
        drafts.id
    );
    drive.set_forced_error(Some(403));
    assert!(bridge.explorer_resolve_favorite(reader, folder).is_err());
    drive.set_forced_error(Some(404));
    assert!(bridge.explorer_resolve_favorite(reader, folder).is_err());
    server.abort();
}

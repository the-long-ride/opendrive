use super::ExplorerServer;
use crate::runtime::bridge::Bridge;
use opendrive_fake_drive::{FakeDrive, FakeFile};
use serde_json::{json, Value};
use uuid::Uuid;

pub(super) fn verify_favorites_pagination(
    bridge: &Bridge,
    reader: &ExplorerServer,
    account: Uuid,
    other: Uuid,
) {
    let parent = bridge
        .explorer_create_favorite_folder(account, None, "Paged favorites")
        .unwrap();
    let foreign = bridge
        .explorer_create_favorite_folder(other, None, "Private favorites")
        .unwrap();
    for index in 0..101 {
        bridge
            .explorer_create_favorite_folder(account, Some(parent), &format!("Folder {index:03}"))
            .unwrap();
    }
    bridge
        .explorer_create_favorite_folder(other, Some(foreign), "Private child")
        .unwrap();
    let list = |args: Value| {
        reader
            .execute("list_favorites", args.as_object().unwrap().clone())
            .unwrap()
    };
    let first = list(json!({"favorite":parent}));
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["next_offset"], 100);
    let second = list(json!({"favorite":parent,"offset":first["next_offset"]}));
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["name"], "Folder 100");
    assert!(second["next_offset"].is_null());
    assert_eq!(list(json!({"favorite":foreign}))["items"], json!([]));
}

pub(super) fn verify_folder_cursors(reader: &ExplorerServer, drive: &FakeDrive) {
    for number in 0..110 {
        drive.add_file(FakeFile {
            id: format!("page-{number}"),
            name: format!("Page {number:03}"),
            mime_type: "text/plain".into(),
            parents: vec!["drive-root".into()],
            ..Default::default()
        });
    }
    let list = |args: Value| reader.execute("list_folder", args.as_object().unwrap().clone());
    let first = list(json!({})).unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    let cursor = first["next_cursor"].as_str().unwrap();
    assert!(list(json!({"cursor": cursor, "folder": first["folder"]})).is_err());
    assert!(list(json!({"cursor": "bad"})).is_err());
    assert!(list(json!({"cursor": "not-a-uuid:10"})).is_err());
    assert!(list(json!({"cursor": "12345678-1234-1234-1234-123456789abc:NaN"})).is_err());
    assert!(list(json!({"folder": first["folder"], "shared":true})).is_err());
    assert!(drive.trash("page-109"));
    let second = list(json!({"cursor":cursor})).unwrap();
    assert!(second["next_cursor"].is_null());
    assert!(second["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["name"] == "Page 109"));
    assert_eq!(list(json!({"cursor":cursor})).unwrap(), second);
    for _ in 0..8 {
        assert!(list(json!({})).unwrap()["next_cursor"].is_string());
    }
    assert!(list(json!({"cursor":cursor})).is_err());
    drive.add_file(FakeFile {
        id: "shared-page".into(),
        name: "Shared outside My Drive".into(),
        mime_type: "text/plain".into(),
        parents: vec!["external-parent".into()],
        ..Default::default()
    });
    drive.mark_shared_with_me("shared-page");
    let shared = list(json!({"shared":true})).unwrap();
    assert_eq!(shared["items"][0]["name"], "Shared outside My Drive");

    drive.set_forced_error(Some(500));
    assert_eq!(list(json!({})), Err("Folder could not be listed"));
    assert_eq!(
        reader.execute("list_trash", Default::default()),
        Err("Drive Trash could not be listed")
    );
    assert_eq!(
        reader.execute("resolve_favorite", Default::default()),
        Err("A favorite is required")
    );
    assert_eq!(
        reader.execute(
            "resolve_favorite",
            json!({"favorite": -1}).as_object().unwrap().clone()
        ),
        Err("Favorite target is unavailable")
    );
    drive.set_forced_error(None);
}

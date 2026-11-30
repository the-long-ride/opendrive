use opendrive_drive::{DriveClient, DriveError};
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use std::sync::Arc;

fn add_file(drive: &FakeDrive, id: &str, mime_type: &str, parent: &str) {
    drive.add_file(FakeFile {
        id: id.into(),
        name: id.into(),
        mime_type: mime_type.into(),
        parents: vec![parent.into()],
        ..Default::default()
    });
}

#[tokio::test]
async fn lists_trash_folders_and_restores_or_deletes_only_trashed_items() {
    let drive = Arc::new(FakeDrive::new());
    for (id, mime, parent) in [
        ("folder", "application/vnd.google-apps.folder", "root"),
        ("child", "text/plain", "folder"),
        ("file", "text/plain", "root"),
    ] {
        add_file(&drive, id, mime, parent);
    }
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let base = format!("http://{addr}/drive/v3");
    let client = DriveClient::with_base_urls("token".into(), &base, &base);
    client.trash("folder").await.unwrap();
    client.trash("file").await.unwrap();
    let page = client.list_trashed(None, None).await.unwrap();
    assert_eq!(
        page.files.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        ["file", "folder"]
    );
    let children = client.list_trashed(Some("folder"), None).await.unwrap();
    assert_eq!(children.files[0].id, "child");
    assert!(children.files[0].trashed);
    assert!(!children.files[0].explicitly_trashed);
    assert!(matches!(
        client.restore_trashed("child").await,
        Err(DriveError::Other(_))
    ));
    client.restore_trashed("file").await.unwrap();
    assert!(!drive.get_file("file").unwrap().trashed);
    assert!(matches!(
        client.delete_trashed_permanently("file").await,
        Err(DriveError::Other(_))
    ));
    client.delete_trashed_permanently("folder").await.unwrap();
    assert!(drive.get_file("child").is_none());
    assert!(drive.get_file("folder").is_none());
    assert!(client
        .list_trashed(None, None)
        .await
        .unwrap()
        .files
        .is_empty());
    server.abort();
}

#[tokio::test]
async fn filtered_trash_pages_preserve_the_drive_cursor() {
    let drive = Arc::new(FakeDrive::new());
    add_file(
        &drive,
        "folder",
        "application/vnd.google-apps.folder",
        "root",
    );
    for i in 0..100 {
        add_file(&drive, &format!("child-{i:03}"), "text/plain", "folder");
    }
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let base = format!("http://{addr}/drive/v3");
    let client = DriveClient::with_base_urls("token".into(), &base, &base);
    client.trash("folder").await.unwrap();

    let page = client.list_trashed(None, None).await.unwrap();
    assert!(page.files.is_empty());
    let next = page
        .next_page_token
        .expect("inherited children filled the first page");
    let last = client.list_trashed(None, Some(&next)).await.unwrap();
    assert_eq!(last.files[0].id, "folder");
    assert!(last.files[0].explicitly_trashed);
    assert!(last.next_page_token.is_none());

    drive.push_error(429);
    assert_eq!(
        client
            .list_trashed(Some("folder"), None)
            .await
            .unwrap()
            .files
            .len(),
        100
    );
    assert!(matches!(
        client.list_trashed(Some("folder/child"), None).await,
        Err(DriveError::Other(_))
    ));
    server.abort();
}

#[tokio::test]
async fn restores_parent_without_restoring_explicitly_trashed_descendant() {
    let drive = Arc::new(FakeDrive::new());
    add_file(
        &drive,
        "folder",
        "application/vnd.google-apps.folder",
        "root",
    );
    add_file(
        &drive,
        "nested",
        "application/vnd.google-apps.folder",
        "folder",
    );
    add_file(&drive, "retained", "text/plain", "nested");
    add_file(&drive, "restored", "text/plain", "nested");
    add_file(&drive, "partial", "text/plain", "nested");
    drive.set_file_shared_drive("nested", "shared-drive");
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let base = format!("http://{addr}/drive/v3");
    let client = DriveClient::with_base_urls("token".into(), &base, &base);
    client.trash("retained").await.unwrap();
    client.trash("partial").await.unwrap();
    client.trash("folder").await.unwrap();

    let nested = client.list_trashed(Some("nested"), None).await.unwrap();
    assert_eq!(nested.files.len(), 3);
    assert!(nested.files.iter().all(|item| item.trashed));
    assert!(client.file_details("restored").await.unwrap().trashed);
    assert_eq!(
        client.restore_trashed("partial").await.unwrap(),
        opendrive_drive::RestoreStatus::ParentInTrash
    );
    assert!(
        !client
            .file_details("partial")
            .await
            .unwrap()
            .explicitly_trashed
    );
    assert_eq!(
        client.restore_trashed("folder").await.unwrap(),
        opendrive_drive::RestoreStatus::Restored
    );
    assert!(!client.file_details("restored").await.unwrap().trashed);
    let root = client.list_trashed(None, None).await.unwrap();
    assert_eq!(root.files[0].id, "retained");
    assert_eq!(root.files.len(), 1);
    server.abort();
}

#[tokio::test]
async fn checks_each_mutation_capability_on_the_current_file() {
    let drive = Arc::new(FakeDrive::new());
    add_file(&drive, "deletable", "text/plain", "root");
    add_file(&drive, "restorable", "text/plain", "root");
    let (addr, server) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let base = format!("http://{addr}/drive/v3");
    let client = DriveClient::with_base_urls("token".into(), &base, &base);
    client.trash("deletable").await.unwrap();
    client.trash("restorable").await.unwrap();
    drive.set_trash_capabilities("deletable", true, false);
    drive.set_trash_capabilities("restorable", false, true);

    assert!(matches!(
        client.restore_trashed("deletable").await,
        Err(DriveError::Other(_))
    ));
    assert!(matches!(
        client.delete_trashed_permanently("restorable").await,
        Err(DriveError::Other(_))
    ));
    assert!(drive.get_file("deletable").unwrap().trashed);
    assert!(drive.get_file("restorable").unwrap().trashed);
    client
        .delete_trashed_permanently("deletable")
        .await
        .unwrap();
    client.restore_trashed("restorable").await.unwrap();
    assert!(matches!(
        client.delete_trashed_permanently("deletable").await,
        Err(DriveError::NotFound)
    ));
    server.abort();
}

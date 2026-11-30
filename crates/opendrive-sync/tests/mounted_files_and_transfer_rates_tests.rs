use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use opendrive_store::Store;
use opendrive_sync::{Kind, NodeId, SyncEngine, VfsEngine};
use std::ffi::OsStr;
use std::sync::Arc;
use uuid::Uuid;

#[tokio::test]
async fn local_scan_uses_the_mount_name_for_each_indexed_node() {
    let mount = std::env::temp_dir().join(format!("od-scan-{}", Uuid::new_v4()));
    let engine = SyncEngine::new(Store::open_in_memory().unwrap());
    let root = engine.seed_root_account(Uuid::new_v4(), "Drive").unwrap();
    let folder = engine
        .create(root, OsStr::new("Tools: current"), Kind::Folder)
        .await
        .unwrap();
    let mount_folder = mount.join("Tools_ current");
    std::fs::create_dir_all(&mount_folder).unwrap();
    engine
        .create(folder.id, OsStr::new("indexed:.exe"), Kind::File)
        .await
        .unwrap();
    std::fs::write(mount_folder.join("indexed_.exe"), b"indexed").unwrap();
    std::fs::write(mount_folder.join("local.exe"), b"local").unwrap();
    std::fs::create_dir(mount_folder.join("subfolder")).unwrap();

    let files = engine
        .unindexed_local_files(root, folder.id, &mount, project_names)
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "local.exe");
    assert_eq!(files[0].size, 5);
    assert_eq!(files[0].path, mount_folder.join("local.exe"));
    assert!(engine
        .unindexed_local_files(root, 0, &mount, project_names)
        .is_none());
    std::fs::remove_dir_all(mount).unwrap();
}

fn project_names(entries: Vec<(String, NodeId, bool, u64)>) -> Vec<(String, NodeId, bool, u64)> {
    entries
        .into_iter()
        .map(|(name, id, folder, size)| (name.replace(':', "_"), id, folder, size))
        .collect()
}

#[tokio::test]
async fn account_clients_feed_the_same_directional_transfer_meter() {
    let drive = Arc::new(FakeDrive::new());
    drive.add_file(FakeFile {
        id: "media".into(),
        name: "media.bin".into(),
        size: 10,
        parents: vec!["root".into()],
        content: b"0123456789".to_vec(),
        ..Default::default()
    });
    let (addr, server) = FakeDriveServer::start(drive).await;
    let client = || {
        DriveClient::with_base_urls(
            "test".into(),
            format!("http://{addr}/drive/v3"),
            format!("http://{addr}/upload/drive/v3"),
        )
    };
    let engine = SyncEngine::new(Store::open_in_memory().unwrap());
    let (reader, writer) = (Uuid::new_v4(), Uuid::new_v4());
    engine.set_drive_client(reader, client());
    engine.set_drive_client(writer, client());
    let reader = engine.drive_client_for(reader).unwrap();
    let writer = engine.drive_client_for(writer).unwrap();
    let session = writer
        .create_resumable(&serde_json::json!({"name": "test.bin"}))
        .await
        .unwrap();
    let (download, upload) = tokio::join!(
        reader.download_range("media", 0, 10),
        writer.upload_chunk(&session, 0, 8, b"uploaded"),
    );
    assert_eq!(download.unwrap().as_ref(), b"0123456789");
    assert!(upload.unwrap().is_some());
    let rates = engine.transfer_rates();
    assert_eq!(rates.download_bytes_per_sec, 5);
    assert_eq!(rates.upload_bytes_per_sec, 4);
    server.abort();
}

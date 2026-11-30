use super::{server::ExplorerServer, SessionGrant};
use opendrive_core::Settings;
use opendrive_drive::DriveClient;
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use serde_json::{json, Value};
use std::sync::Arc;
use uuid::Uuid;

#[path = "listing_checks.rs"]
mod listing_checks;

#[tokio::test]
async fn granted_tools_change_only_the_selected_drive() {
    let drive = Arc::new(FakeDrive::new());
    drive.set_root_real_id("drive-root");
    let content = b"test file contents";
    for (id, name, mime, bytes) in [
        ("doc", "draft.txt", "text/plain", content.as_slice()),
        (
            "dest",
            "Destination",
            "application/vnd.google-apps.folder",
            &[][..],
        ),
        ("trash", "Discarded.txt", "text/plain", &[][..]),
    ] {
        drive.add_file(FakeFile {
            id: id.into(),
            name: name.into(),
            mime_type: mime.into(),
            parents: vec!["drive-root".into()],
            size: bytes.len() as u64,
            content: bytes.to_vec(),
            ..Default::default()
        });
    }
    assert!(drive.trash("trash"));
    let (addr, job) = FakeDriveServer::start(Arc::clone(&drive)).await;
    tokio::task::spawn_blocking(move || {
        let data = std::env::temp_dir().join(format!("od-mcp-{}", Uuid::new_v4()));
        let config = data.join("config");
        std::fs::create_dir_all(&config).unwrap();
        let bridge = crate::runtime::ui::build_bridge_in_dirs(
            opendrive_core::AppController::new(Settings::default()),
            Some(config.clone()),
            Some(&data),
        )
        .unwrap()
        .with_mount_manager(Arc::new(
            crate::runtime::mount_manager::MountManager::new_null()
                .with_mount_root(data.join("mount")),
        ));
        assert!(crate::runtime::ui::lock_local_data(&data, true).is_err());
        let add = |name: &str| {
            bridge
                .add_account(
                    name.into(),
                    format!("{name}@example.test"),
                    name.into(),
                    false,
                )
                .unwrap()
                .accounts
                .into_iter()
                .find(|account| account.nickname == name)
                .unwrap()
                .id
        };
        let account = add("selected");
        let other = add("foreign");
        let other_root = bridge.explorer_root_node(other).unwrap();
        bridge.engine().set_drive_client(
            account,
            DriveClient::with_base_urls(
                "secret-test-token".into(),
                format!("http://{addr}/drive/v3"),
                format!("http://{addr}/upload/drive/v3"),
            ),
        );
        let call = |server: &ExplorerServer, tool, args: Value| {
            server.execute(tool, args.as_object().unwrap().clone())
        };
        let reader = ExplorerServer::new(
            bridge.clone(),
            SessionGrant::new(Some(account), false).unwrap(),
        );
        let root = call(&reader, "list_folder", json!({})).unwrap();
        let item = |name| {
            root["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["name"] == name)
                .unwrap()["node"]
                .as_u64()
                .unwrap()
        };
        let node = item("draft.txt");
        let destination = item("Destination");
        let unscoped = ExplorerServer::new(bridge.clone(), SessionGrant::new(None, false).unwrap());
        assert_eq!(
            call(&unscoped, "list_folder", json!({})).unwrap_err(),
            "Launch MCP with an explicit account to access Drive"
        );
        assert!(call(&unscoped, "diagnostics", json!({})).is_ok());
        drop(unscoped);
        assert_eq!(
            call(&reader, "list_folder", json!({"folder":node})).unwrap_err(),
            "Folder is unavailable"
        );
        let favorite = bridge
            .explorer_add_favorite(account, None, destination, "Saved")
            .unwrap();
        let favorites = call(&reader, "list_favorites", json!({})).unwrap();
        assert_eq!(favorites["items"][0]["favorite"], favorite);
        let target = call(&reader, "resolve_favorite", json!({"favorite":favorite})).unwrap();
        assert_eq!(target["node"], destination);
        listing_checks::verify_favorites_pagination(&bridge, &reader, account, other);
        let trash = call(&reader, "list_trash", json!({})).unwrap();
        assert_eq!(trash["items"][0]["name"], "Discarded.txt");
        assert!(call(&reader, "list_folder", json!({"folder":other_root})).is_err());
        assert!(call(&reader, "sync_down", json!({"node":node})).is_err());
        assert!(call(&reader, "rename", json!({"node":node,"name":"denied"})).is_err());
        assert_eq!(drive.get_file("doc").unwrap().name, "draft.txt");

        bridge.set_mcp_writes(account, true).unwrap();
        let writer = ExplorerServer::new(
            bridge.clone(),
            SessionGrant::new(Some(account), true)
                .unwrap()
                .bind(&bridge)
                .unwrap(),
        );
        let desktop_writer = writer.clone().with_desktop_mount();
        assert_eq!(
            call(&desktop_writer, "sync_down", json!({"node":node})).unwrap_err(),
            "The desktop account mount is unavailable; wait for the account to connect"
        );
        for (tool, args, expected) in [
            (
                "rename",
                json!({"node":node,"name":"  "}),
                "A new name is required",
            ),
            (
                "move",
                json!({"node":node}),
                "A destination folder is required",
            ),
            (
                "copy",
                json!({"node":node,"destination":node}),
                "Destination is not a folder",
            ),
            (
                "sync_down",
                json!({"node":0}),
                "Item is unavailable in this account",
            ),
        ] {
            assert_eq!(call(&writer, tool, args).unwrap_err(), expected);
        }
        assert!(call(
            &writer,
            "copy",
            json!({"node":node,"destination":other_root})
        )
        .is_err());
        assert!(call(
            &writer,
            "move",
            json!({"node":other_root,"destination":destination})
        )
        .is_err());
        for tool in ["share", "delete", "permanent_delete"] {
            assert!(call(&writer, tool, json!({"node":node})).is_err());
        }
        let downloaded = call(&writer, "sync_down", json!({"node":node})).unwrap();
        assert_eq!(downloaded["downloaded_files"], 1);
        {
            let store = bridge.engine().store().lock();
            store
                .enqueue_upload(destination as i64, "rename", None)
                .unwrap();
            store.enqueue_upload(node as i64, "update", None).unwrap();
        }
        assert!(call(&writer, "sync_up", json!({"node":node})).is_err());
        assert_eq!(drive.get_file("doc").unwrap().content, content);
        let revised = b"new file contents!";
        std::fs::write(data.join("staging").join(format!("{node}.part")), revised).unwrap();
        call(&writer, "sync_up", json!({"node":node})).unwrap();
        assert_eq!(drive.get_file("doc").unwrap().content, revised);
        call(&writer, "sync_clear", json!({"node":node})).unwrap();
        assert_eq!(bridge.engine().store().lock().queue_depth().unwrap(), 1);
        bridge
            .engine()
            .store()
            .lock()
            .mark_node_uploads_done(destination as i64)
            .unwrap();
        bridge
            .account_action("pause", Some(&other.to_string()))
            .unwrap();
        bridge
            .mounts()
            .sync_now(&bridge.ctrl, &bridge.engine, &bridge.secrets)
            .unwrap();
        let mounted = data.join("mount").join("selected");
        std::fs::create_dir_all(mounted.join("Destination")).unwrap();
        std::fs::write(mounted.join("draft.txt"), revised).unwrap();

        call(
            &desktop_writer,
            "rename",
            json!({"node":node,"name":"final.txt"}),
        )
        .unwrap();
        assert_eq!(drive.get_file("doc").unwrap().name, "final.txt");
        assert_eq!(std::fs::read(mounted.join("final.txt")).unwrap(), revised);
        let copied = call(
            &writer,
            "copy",
            json!({"node":node,"destination":destination}),
        )
        .unwrap();
        assert_ne!(copied["node"], node);
        call(
            &writer,
            "rename",
            json!({"node":copied["node"],"name":"copy.txt"}),
        )
        .unwrap();
        call(
            &desktop_writer,
            "move",
            json!({"node":node,"destination":destination}),
        )
        .unwrap();
        assert_eq!(drive.get_file("doc").unwrap().parents, ["dest"]);
        assert_eq!(
            std::fs::read(mounted.join("Destination").join("final.txt")).unwrap(),
            revised
        );
        let folder = call(&reader, "list_folder", json!({"folder":destination})).unwrap();
        assert_eq!(folder["items"].as_array().unwrap().len(), 2);
        listing_checks::verify_folder_cursors(&reader, &drive);

        let diagnostics = call(&reader, "diagnostics", json!({})).unwrap();
        assert_eq!(diagnostics.as_object().unwrap().len(), 2);
        assert_eq!(diagnostics["sync"].as_object().unwrap().len(), 4);
        let detail = diagnostics.to_string();
        for private in [
            "secret-test-token",
            "example.test",
            "final.txt",
            "Destination",
        ] {
            assert!(!detail.contains(private));
        }
        let mut accounts = opendrive_core::load_accounts(&config).unwrap();
        let index = accounts
            .iter()
            .position(|entry| entry.id == account)
            .unwrap();
        let email = std::mem::replace(&mut accounts[index].email, "different@example.test".into());
        opendrive_core::save_accounts(&config, &accounts).unwrap();
        assert!(call(&writer, "rename", json!({"node":node,"name":"different"})).is_err());
        accounts[index].email = email;
        opendrive_core::save_accounts(&config, &accounts).unwrap();
        opendrive_core::save_settings(&config, &Settings::default()).unwrap();
        assert!(call(&writer, "rename", json!({"node":node,"name":"revoked"})).is_err());
        drop((reader, writer, desktop_writer, bridge));
        drop(crate::runtime::ui::lock_local_data(&data, true).unwrap());
        let _ = std::fs::remove_dir_all(data);
    })
    .await
    .unwrap();
    job.abort();
}

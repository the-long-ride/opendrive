use super::*;
use tokio::sync::Notify;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_owner_data_and_invalid_links_do_not_offer_empty_clipboard_values() {
    let drive = seed_drive(
        &[
            ("f1", "Notes", "text/plain", "root", b"notes"),
            ("f2", "Draft", "text/plain", "root", b"draft"),
        ],
        1,
        1000,
    );
    let (bridge, mut app, ctx, account) = open_notes(drive).await;
    let files = Router::new()
        .route("/drive/v3/files/f1", get(|| async {
            json_response(StatusCode::OK, json!({
                "id": "f1", "name": "Notes", "mimeType": "text/plain"
            }))
        }))
        .route("/drive/v3/files/f2", get(|| async {
            json_response(StatusCode::OK, json!({
                "id": "invalid/drive-id", "name": "Draft", "mimeType": "text/plain",
                "webViewLink": "https://invalid.example.test",
                "owners": [{"displayName": "", "emailAddress": "", "photoLink": "data:image/png;base64,invalid"}]
            }))
        }));
    use_collaboration_endpoint(&bridge, account, files).await;

    let action = UiAction::ExplorerCollaboration;
    let notes = eid(&app, account, "Notes");
    app.apply_action(action(CollaborationAction::Open(notes)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has(&texts(&ctx, &mut app), "Owner details unavailable"));

    let draft = eid(&app, account, "Draft");
    app.apply_action(action(CollaborationAction::Open(draft)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "Unknown name"));
    assert!(has(&rendered, "Email unavailable"));
    assert!(!has(&rendered, "Copy Email"));

    app.apply_action(action(CollaborationAction::CopyEmail(0)));
    let output = run_frame(&ctx, &mut app, Vec::new());
    assert!(!output
        .platform_output
        .commands
        .iter()
        .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(_))));

    click(
        &ctx,
        &mut app,
        "Copy Drive Link",
        egui::PointerButton::Primary,
    );
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("Drive link unavailable")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn readonly_collaboration_distinguishes_empty_version_history_from_a_drive_error() {
    let drive = seed_drive(
        &[
            ("f1", "Notes", "text/plain", "root", b"content"),
            (
                "folder",
                "Documents",
                "application/vnd.google-apps.folder",
                "root",
                &[],
            ),
        ],
        1,
        1000,
    );
    let (addr, _) = FakeDriveServer::start(drive).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), Arc::clone(&engine), None);
    let account = add_acct(&bridge, &engine, "Readonly", addr, 1, 1000);
    bridge
        .controller_handle()
        .lock()
        .unwrap()
        .accounts
        .get_account_mut(account)
        .unwrap()
        .read_only = true;
    let mut app = ControlCenterApp::new(bridge.clone());
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    wait_entry(&ctx, &mut app, account, "Notes");
    let note = eid(&app, account, "Notes");
    let folder = eid(&app, account, "Documents");
    let root = bridge.explorer_root_node(account).unwrap();
    assert_eq!(
        bridge.explorer_file_details(account, root).unwrap_err(),
        "Select a file or folder on Google Drive"
    );
    assert_eq!(
        bridge
            .explorer_revisions(account, folder, None)
            .unwrap_err(),
        "Version history is available for files"
    );

    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(folder)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "This account is read-only."));
    assert!(!has(&rendered, "Version history"));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: true }));
    assert!(!app.explorer.is_busy(account));

    use_collaboration_endpoint(
        &bridge,
        account,
        Router::new()
            .route(
                "/drive/v3/files/f1",
                get(|| async {
                    json_response(
                        StatusCode::OK,
                        json!({"id": "f1", "name": "Notes", "mimeType": "text/plain"}),
                    )
                }),
            )
            .route(
                "/drive/v3/files/f1/revisions",
                get(|| async { json_response(StatusCode::OK, json!({"revisions": []})) }),
            ),
    )
    .await;
    app.apply_action(action(CollaborationAction::Open(note)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has(
        &texts(&ctx, &mut app),
        "Google Drive returned no revisions."
    ));

    use_collaboration_endpoint(&bridge, account, Router::new()).await;
    app.apply_action(action(CollaborationAction::Open(note)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(rendered.iter().filter(|text| *text == "not found").count() >= 2);
    assert!(!has(&rendered, "Google Drive returned no revisions."));
    assert!(!has(&rendered, "Confirm and Send"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn copying_owner_email_cancels_an_older_pending_drive_link_copy() {
    let drive = seed_drive(
        &[
            ("f1", "Notes", "text/plain", "root", b"notes"),
            ("f2", "Draft", "text/plain", "root", b"draft"),
        ],
        1,
        1000,
    );
    let owner_email = drive.about().email;
    let (bridge, mut app, ctx, account) = open_notes(drive).await;
    let notes = eid(&app, account, "Notes");
    let draft = eid(&app, account, "Draft");
    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(notes)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));

    let (started, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let files = Router::new().route(
        "/drive/v3/files/f2",
        get({
            let (started, release) = (Arc::clone(&started), Arc::clone(&release));
            move || {
                let (started, release) = (Arc::clone(&started), Arc::clone(&release));
                async move {
                    started.notify_one();
                    release.notified().await;
                    json_response(
                        StatusCode::OK,
                        json!({"id": "f2", "name": "Draft", "mimeType": "text/plain"}),
                    )
                }
            }
        }),
    );
    use_collaboration_endpoint(&bridge, account, files).await;
    app.apply_action(action(CollaborationAction::CopyLink(draft)));
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    app.apply_action(action(CollaborationAction::CopyEmail(0)));
    assert!(has_copy_text(
        &run_frame(&ctx, &mut app, Vec::new()),
        &owner_email
    ));
    release.notify_one();
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert_eq!(
        app.notice.as_ref().map(|notice| notice.message.as_str()),
        Some("Copied owner email")
    );
}

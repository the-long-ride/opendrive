use super::*;
use axum::extract::Path;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn newer_drive_link_copy_wins_when_the_first_request_finishes_last() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let notes = eid(&app, account, "Notes");
    let draft = eid(&app, account, "Draft");
    let first = PendingResponse::default();
    use_collaboration_endpoint(
        &bridge,
        account,
        Router::new().route(
            "/drive/v3/files/{id}",
            get({
                let first = first.clone();
                move |Path(id): Path<String>| {
                    let first = first.clone();
                    async move {
                        if id == "f1" {
                            first.pause().await;
                        }
                        json_response(
                            StatusCode::OK,
                            json!({"id": id, "name": "File", "mimeType": "text/plain"}),
                        )
                    }
                }
            }),
        ),
    )
    .await;

    app.apply_action(UiAction::ExplorerCollaboration(
        CollaborationAction::CopyLink(notes),
    ));
    first.wait_for_request().await;
    app.apply_action(UiAction::ExplorerCollaboration(
        CollaborationAction::CopyLink(draft),
    ));
    let newer_link = "https://drive.google.com/open?id=f2";
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = run_frame(&ctx, &mut app, Vec::new());
        if has_copy_text(&frame, newer_link) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "newer request did not copy its link"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    first.complete();
    expect_no_clipboard_write(&ctx, &mut app, account).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_and_reopening_explorer_cancels_the_pending_drive_link() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let notes = eid(&app, account, "Notes");
    let response = PendingResponse::default();
    use_collaboration_endpoint(
        &bridge,
        account,
        Router::new().route(
            "/drive/v3/files/f1",
            get({
                let response = response.clone();
                move || {
                    let response = response.clone();
                    async move {
                        response.pause().await;
                        json_response(
                            StatusCode::OK,
                            json!({"id": "f1", "name": "Notes", "mimeType": "text/plain"}),
                        )
                    }
                }
            }),
        ),
    )
    .await;

    app.apply_action(UiAction::ExplorerCollaboration(
        CollaborationAction::CopyLink(notes),
    ));
    response.wait_for_request().await;
    app.apply_action(UiAction::CloseExplorer);
    assert!(!app.explorer.open);
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    assert!(app.explorer.open);
    response.complete();
    expect_no_clipboard_write(&ctx, &mut app, account).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn copying_from_an_open_dialog_uses_its_loaded_drive_link_when_drive_is_unavailable() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let notes = eid(&app, account, "Notes");
    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(notes)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    use_collaboration_endpoint(&bridge, account, Router::new()).await;

    app.apply_action(action(CollaborationAction::CopyLink(notes)));
    assert!(has_copy_text(
        &run_frame(&ctx, &mut app, Vec::new()),
        "https://drive.google.com/open?id=f1"
    ));
    assert!(!app.explorer.is_busy(account));
}

async fn expect_no_clipboard_write(ctx: &egui::Context, app: &mut ControlCenterApp, account: Uuid) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = run_frame(ctx, app, Vec::new());
        assert!(
            !frame
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyText(_))),
            "an obsolete request wrote to the clipboard"
        );
        if !app.explorer.is_busy(account) {
            break;
        }
        assert!(Instant::now() < deadline, "obsolete request did not finish");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

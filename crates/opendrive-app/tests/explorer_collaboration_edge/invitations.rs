use super::*;
use axum::routing::post;
use std::sync::Mutex;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invitations_report_each_permission_failure_and_continue_to_later_recipients() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (bridge, app, _, account) = open_notes(drive).await;
    let node = eid(&app, account, "Notes");
    let files = Router::new()
        .route(
            "/drive/v3/files/f1",
            get(|| async {
                json_response(
                    StatusCode::OK,
                    json!({
                        "id": "f1", "name": "Notes", "mimeType": "text/plain",
                        "capabilities": {"canShare": true}
                    }),
                )
            }),
        )
        .route(
            "/drive/v3/files/f1/permissions",
            post(|body: String| async move {
                let body: Value = serde_json::from_str(&body).unwrap();
                let status = match body["emailAddress"].as_str() {
                    Some("missing@example.test") => StatusCode::NOT_FOUND,
                    Some("limited@example.test") => StatusCode::TOO_MANY_REQUESTS,
                    Some("unknown@example.test") => StatusCode::BAD_GATEWAY,
                    Some("accepted@example.test") if body["role"] == "commenter" => StatusCode::OK,
                    _ => StatusCode::BAD_REQUEST,
                };
                json_response(status, json!({"reason": "private upstream diagnostic"}))
            }),
        );
    use_collaboration_endpoint(&bridge, account, files).await;
    let input =
        "missing@example.test, limited@example.test, unknown@example.test, accepted@example.test";
    let recipients = InviteRecipients::parse(input).unwrap();
    let outcomes = bridge
        .explorer_invite(account, node, &recipients, ShareRole::Commenter)
        .unwrap();
    let observed = outcomes
        .iter()
        .map(|outcome| (outcome.email.as_str(), outcome.error.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        observed,
        [
            ("missing@example.test", Some("Item not found")),
            ("limited@example.test", Some("Rate limited by Google Drive")),
            (
                "unknown@example.test",
                Some("Google Drive could not confirm this invitation")
            ),
            ("accepted@example.test", None),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sharing_stops_sending_remaining_recipients_when_the_account_becomes_readonly() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (bridge, app, _, account) = open_notes(drive).await;
    let node = eid(&app, account, "Notes");
    let sent = Arc::new(Mutex::new(Vec::new()));
    let files = Router::new()
        .route(
            "/drive/v3/files/f1",
            get(|| async {
                json_response(
                    StatusCode::OK,
                    json!({
                        "id": "f1", "name": "Notes", "mimeType": "text/plain",
                        "capabilities": {"canShare": true}
                    }),
                )
            }),
        )
        .route(
            "/drive/v3/files/f1/permissions",
            post({
                let controller = bridge.controller_handle();
                let sent = Arc::clone(&sent);
                move |body: String| {
                    let (controller, sent) = (Arc::clone(&controller), Arc::clone(&sent));
                    async move {
                        let body: Value = serde_json::from_str(&body).unwrap();
                        let email = body["emailAddress"].as_str().unwrap();
                        sent.lock().unwrap().push(email.to_owned());
                        controller
                            .lock()
                            .unwrap()
                            .accounts
                            .get_account_mut(account)
                            .unwrap()
                            .read_only = true;
                        json_response(StatusCode::OK, json!({"id": email}))
                    }
                }
            }),
        );
    use_collaboration_endpoint(&bridge, account, files).await;
    let recipients = InviteRecipients::parse("first@example.test, second@example.test").unwrap();
    let outcomes = bridge
        .explorer_invite(account, node, &recipients, ShareRole::Viewer)
        .unwrap();
    assert_eq!(sent.lock().unwrap().as_slice(), ["first@example.test"]);
    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].email, "first@example.test");
    assert_eq!(outcomes[0].error, None);
    assert_eq!(outcomes[1].email, "second@example.test");
    assert_eq!(outcomes[1].error.as_deref(), Some("account is read-only"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_sharing_preflight_keeps_entered_recipients_in_the_dialog() {
    let drive = seed_drive(
        &[("f1", "Notes", "text/plain", "root", b"content")],
        1,
        1000,
    );
    let (_, mut app, ctx, account) = open_notes(Arc::clone(&drive)).await;
    let node = eid(&app, account, "Notes");
    app.apply_action(UiAction::ExplorerCollaboration(CollaborationAction::Open(
        node,
    )));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    click(
        &ctx,
        &mut app,
        "Email addresses separated by commas or new lines",
        egui::PointerButton::Primary,
    );
    let address = "invitee@example.test";
    send_frame(&ctx, &mut app, vec![egui::Event::Text(address.into())]);

    drive.set_forced_error(Some(404));
    click(
        &ctx,
        &mut app,
        "Confirm and Send",
        egui::PointerButton::Primary,
    );
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    let rendered = texts(&ctx, &mut app);
    assert!(has(&rendered, "not found"));
    assert!(has(&rendered, address));
    assert!(drive.granted_permissions().is_empty());

    drive.set_forced_error(None);
    click(
        &ctx,
        &mut app,
        "Confirm and Send",
        egui::PointerButton::Primary,
    );
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has_sub(
        &texts(&ctx, &mut app),
        "invitee@example.test · Invitation sent"
    ));
    assert_eq!(
        drive.granted_permissions(),
        [("f1".into(), address.into(), "reader".into())]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pending_confirmation_is_guarded_and_retry_sends_only_failed_recipients() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let response = PendingResponse::default();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let files = Router::new()
        .route(
            "/drive/v3/files/f1",
            get(|| async {
                json_response(
                    StatusCode::OK,
                    json!({
                        "id": "f1", "name": "Notes", "mimeType": "text/plain",
                        "capabilities": {"canShare": true}
                    }),
                )
            }),
        )
        .route(
            "/drive/v3/files/f1/permissions",
            post({
                let (response, sent) = (response.clone(), Arc::clone(&sent));
                move |body: String| {
                    let (response, sent) = (response.clone(), Arc::clone(&sent));
                    async move {
                        let body: Value = serde_json::from_str(&body).unwrap();
                        let email = body["emailAddress"].as_str().unwrap();
                        let position = {
                            let mut sent = sent.lock().unwrap();
                            sent.push(email.to_owned());
                            sent.len()
                        };
                        match position {
                            1 => {
                                response.pause().await;
                                json_response(StatusCode::OK, json!({"id": "permission-one"}))
                            }
                            2 => json_response(StatusCode::FORBIDDEN, json!({"error": "denied"})),
                            _ => json_response(StatusCode::OK, json!({"id": "permission-two"})),
                        }
                    }
                }
            }),
        );
    use_collaboration_endpoint(&bridge, account, files).await;

    let action = UiAction::ExplorerCollaboration;
    let notes = eid(&app, account, "Notes");
    let draft = eid(&app, account, "Draft");
    app.apply_action(action(CollaborationAction::Open(notes)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    click(
        &ctx,
        &mut app,
        "Email addresses separated by commas or new lines",
        egui::PointerButton::Primary,
    );
    send_frame(
        &ctx,
        &mut app,
        vec![egui::Event::Text(
            "first@example.test, retry@example.test".into(),
        )],
    );
    app.apply_action(action(CollaborationAction::ConfirmInvites));
    response.wait_for_request().await;
    app.apply_action(action(CollaborationAction::ConfirmInvites));
    app.apply_action(action(CollaborationAction::Open(draft)));
    app.apply_action(UiAction::CloseExplorer);
    response.complete();
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(app.explorer.open);
    assert!(has(&rendered, "first@example.test · Invitation sent"));
    assert!(has(&rendered, "retry@example.test · Access denied"));
    assert_eq!(
        sent.lock().unwrap().as_slice(),
        ["first@example.test", "retry@example.test"]
    );

    app.apply_action(action(CollaborationAction::ConfirmInvites));
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has(&rendered, "retry@example.test · Invitation sent"));
    assert_eq!(
        sent.lock().unwrap().as_slice(),
        [
            "first@example.test",
            "retry@example.test",
            "retry@example.test"
        ]
    );
}

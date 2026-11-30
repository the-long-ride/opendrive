use super::*;
use axum::extract::Path;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_owner_details_cannot_replace_the_current_dialog_owner() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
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
                        let owner = if id == "f1" {
                            first.pause().await;
                            "Old owner"
                        } else {
                            "Current owner"
                        };
                        json_response(
                            StatusCode::OK,
                            json!({
                                "id": id, "name": "File", "mimeType": "text/plain",
                                "owners": [{"displayName": owner}]
                            }),
                        )
                    }
                }
            }),
        ),
    )
    .await;

    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(eid(
        &app, account, "Notes",
    ))));
    first.wait_for_request().await;
    app.apply_action(action(CollaborationAction::Open(eid(
        &app, account, "Draft",
    ))));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !has(&texts(&ctx, &mut app), "Current owner") {
        assert!(Instant::now() < deadline, "current owner did not load");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    first.complete();
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has(&rendered, "Current owner"));
    assert!(!has(&rendered, "Old owner"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revisions_from_a_dismissed_dialog_do_not_fill_a_reopened_dialog() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let response = PendingResponse::default();
    use_collaboration_endpoint(
        &bridge,
        account,
        Router::new()
            .route("/drive/v3/files/f1", get(|| async {
                json_response(StatusCode::OK, json!({"id": "f1", "name": "Notes", "mimeType": "text/plain"}))
            }))
            .route("/drive/v3/files/f1/revisions", get({
                let response = response.clone();
                move || {
                    let response = response.clone();
                    async move {
                        response.pause().await;
                        json_response(StatusCode::OK, json!({"revisions": [{"id": "old-revision"}], "nextPageToken": "old-page"}))
                    }
                }
            })),
    )
    .await;

    let action = UiAction::ExplorerCollaboration;
    let notes = eid(&app, account, "Notes");
    app.apply_action(action(CollaborationAction::Open(notes)));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    response.wait_for_request().await;
    app.apply_action(UiAction::ExplorerDismissModal);
    app.apply_action(action(CollaborationAction::Open(notes)));
    response.complete();
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert!(has(&rendered, "Load Version History"));
    assert!(!has_sub(&rendered, "old-revision"));
    assert!(!has(&rendered, "Load More Versions"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_history_actions_during_loading_request_one_page_and_allow_a_retry() {
    let (bridge, mut app, ctx, account) = open_two_items().await;
    let response = PendingResponse::default();
    let requests = Arc::new(AtomicUsize::new(0));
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
                get({
                    let (response, requests) = (response.clone(), Arc::clone(&requests));
                    move || {
                        let (response, requests) = (response.clone(), Arc::clone(&requests));
                        async move {
                            if requests.fetch_add(1, Ordering::SeqCst) == 0 {
                                response.pause().await;
                                return json_response(
                                    StatusCode::BAD_REQUEST,
                                    json!({"error": "History temporarily unavailable"}),
                                );
                            }
                            json_response(
                                StatusCode::OK,
                                json!({"revisions": [{"id": "restored"}]}),
                            )
                        }
                    }
                }),
            ),
    )
    .await;

    let action = UiAction::ExplorerCollaboration;
    app.apply_action(action(CollaborationAction::Open(eid(
        &app, account, "Notes",
    ))));
    wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    response.wait_for_request().await;
    for restart in [false, true] {
        app.apply_action(action(CollaborationAction::LoadVersions { restart }));
    }
    response.complete();
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert!(has_sub(&rendered, "History temporarily unavailable"));
    assert!(has(&rendered, "Load Version History"));

    app.apply_action(action(CollaborationAction::LoadVersions { restart: false }));
    let rendered = wait_until(&ctx, &mut app, |app| !app.explorer.is_busy(account));
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    assert!(has_sub(&rendered, "Revision restored"));
    assert!(!has_sub(&rendered, "History temporarily unavailable"));
}

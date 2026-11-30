use super::*;

#[tokio::test]
async fn drive_activity_retains_event_order_across_pages_with_sparse_details() {
    let (client, server) = activity_client(vec![
        (
            None,
            "200 OK",
            json!({
                "activities": [{
                    "primaryActionDetail": {"edit": {}},
                    "timeRange": {"startTime": "2026-11-27T01:00:00Z"},
                    "targets": [
                        {"driveItem": {"title": null}},
                        {"driveItem": {"title": "First valid title"}},
                        {"drive": {"title": "Later title"}}
                    ]
                }],
                "nextPageToken": "next"
            })
            .to_string(),
        ),
        (
            Some("next"),
            "200 OK",
            json!({"activities": [{
                "primaryActionDetail": {"move": {}},
                "timestamp": "2026-11-26T18:00:00Z",
                "targets": [{"driveItem": {"title": "Movement"}}]
            }]})
            .to_string(),
        ),
    ])
    .await;
    let events = client.recent_activity("file-id", false).await.unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].label(), "Edited");
    assert_eq!(events[0].target.as_deref(), Some("First valid title"));
    assert_eq!(events[0].time, None);
    assert_eq!(events[1].label(), "Moved");
    assert_eq!(events[1].target.as_deref(), Some("Movement"));
    assert_eq!(events[1].time.as_deref(), Some("2026-11-26T18:00:00Z"));
    server.await.unwrap();
}

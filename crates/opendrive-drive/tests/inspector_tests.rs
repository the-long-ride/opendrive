use opendrive_drive::{ActivityError, DriveClient, PreviewKind};
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[tokio::test]
async fn drive_activity_queries_a_file_or_folder_and_maps_recent_events() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for (key, page, event, failure) in [
            ("itemName", None, None, None),
            ("itemName", Some("next"), Some("edit"), None),
            ("ancestorName", None, Some("move"), None),
            ("itemName", None, None, Some("SERVICE_DISABLED")),
            (
                "itemName",
                None,
                None,
                Some("ACCESS_TOKEN_SCOPE_INSUFFICIENT"),
            ),
            ("itemName", None, None, Some("ORG_POLICY_VIOLATION")),
        ] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert_eq!(line.trim(), "POST /activity:query HTTP/1.1");
            let mut size = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    size = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; size];
            reader.read_exact(&mut body).await.unwrap();
            let body = serde_json::from_slice::<Value>(&body).unwrap();
            assert_eq!(body[key], "items/file-id");
            assert_eq!(body["pageSize"], 15);
            assert_eq!(body["pageToken"].as_str(), page);
            let (status, reply) = match (event, failure) {
                (_, Some(reason)) => (
                    "403 Forbidden",
                    json!({"error":{"details":[{"reason":reason}]}}),
                ),
                (None, None) => ("200 OK", json!({"activities": [], "nextPageToken": "next"})),
                (Some(event), None) => (
                    "200 OK",
                    json!({"activities":[{"primaryActionDetail":{(event):{}},
                    "targets":[{"driveItem":{"title":"Notes"}}],
                    "timeRange":{"endTime":"2026-11-27T19:30:00Z"}}]}),
                ),
            };
            let response = reply.to_string();
            stream.write_all(format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()
            ).as_bytes()).await.unwrap();
        }
    });
    let drive = DriveClient::with_base_urls("fake-token".into(), &base, &base)
        .with_activity_endpoint(format!("{base}/activity:query"));
    for (folder, label) in [(false, "Edited"), (true, "Moved")] {
        let activity = drive.recent_activity("file-id", folder).await.unwrap();
        assert_eq!(activity[0].label(), label);
        assert_eq!(activity[0].target.as_deref(), Some("Notes"));
        assert_eq!(activity[0].time.as_deref(), Some("2026-11-27T19:30:00Z"));
    }
    for expected in [
        ActivityError::ApiDisabled,
        ActivityError::ConsentRequired,
        ActivityError::Unavailable,
    ] {
        assert_eq!(
            drive.recent_activity("file-id", false).await.unwrap_err(),
            expected
        );
    }
    server.await.unwrap();
}

#[tokio::test]
async fn text_preview_caps_download_and_rejects_untrusted_thumbnails() {
    let fake = Arc::new(FakeDrive::new());
    fake.add_file(FakeFile {
        id: "notes".into(),
        name: "notes.txt".into(),
        mime_type: "text/plain".into(),
        content: vec![b'T'; 8192],
        size: 8192,
        ..FakeFile::default()
    });
    let (addr, server) = FakeDriveServer::start(fake).await;
    let base = format!("http://{addr}/drive/v3");
    let drive = DriveClient::with_base_urls("token".into(), &base, &base);
    let bytes = drive
        .preview_file_bytes("notes", PreviewKind::TextExcerpt)
        .await
        .unwrap();
    assert_eq!(bytes, vec![b'T'; 4096]);
    assert!(drive
        .thumbnail_bytes(&format!("http://{addr}/assets/thumb"))
        .await
        .is_err());
    server.abort();
}

type ActivityResponse<'a> = (Option<&'a str>, &'a str, String);

async fn activity_client(
    responses: Vec<ActivityResponse<'static>>,
) -> (DriveClient, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let client = DriveClient::with_base_urls("activity-token".into(), &base, &base)
        .with_activity_endpoint(format!("{base}/activity:query"));
    let server = tokio::spawn(async move {
        for (page, status, reply) in responses {
            let (stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert_eq!(line.trim(), "POST /activity:query HTTP/1.1");
            let mut length = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).await.unwrap();
            let body = serde_json::from_slice::<Value>(&body).unwrap();
            assert_eq!(body["itemName"], "items/file-id");
            assert_eq!(body["pageToken"].as_str(), page);
            assert_eq!(body["consolidationStrategy"], json!({"none": {}}));
            reader
                .get_mut()
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                        reply.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        }
    });
    (client, server)
}

#[tokio::test]
async fn drive_activity_stops_at_the_event_limit_and_reads_shared_drive_targets() {
    let action_labels = [
        ("create", "Created"),
        ("rename", "Renamed"),
        ("delete", "Deleted"),
        ("restore", "Restored"),
        ("permissionChange", "Changed permissions"),
        ("comment", "Commented"),
        ("dlpChange", "Changed data protection"),
        ("reference", "Referenced"),
        ("settingsChange", "Changed settings"),
        ("appliedLabelChange", "Changed labels"),
        ("unknownAction", "Updated"),
    ];
    let mut activities = vec![json!({})];
    activities.extend(action_labels.iter().map(|(action, _)| {
        json!({
            "primaryActionDetail": {(*action): {}},
            "targets": [{"fileComment": {}}, {"drive": {"title": "Shared workspace"}}],
            "timestamp": "2026-11-28T06:00:00Z",
            "timeRange": {"endTime": "2026-11-28T07:00:00Z"}
        })
    }));
    let (client, server) = activity_client(vec![
        (
            None,
            "200 OK",
            json!({"activities": activities, "nextPageToken": "more"}).to_string(),
        ),
        (
            Some("more"),
            "200 OK",
            json!({"activities": vec![json!({}); 15], "nextPageToken": "unused"}).to_string(),
        ),
    ])
    .await;
    let events = client.recent_activity("file-id", false).await.unwrap();
    assert_eq!(events.len(), 15);
    assert_eq!(events[0].label(), "Updated");
    assert_eq!(events[0].target, None);
    assert_eq!(events[0].time, None);
    for (event, (_, label)) in events[1..].iter().zip(action_labels) {
        assert_eq!(event.label(), label);
        assert_eq!(event.target.as_deref(), Some("Shared workspace"));
        assert_eq!(event.time.as_deref(), Some("2026-11-28T06:00:00Z"));
    }
    server.await.unwrap();
}

#[tokio::test]
async fn drive_activity_bounds_empty_pages_and_repeated_page_tokens() {
    let empty_page = |page, next| {
        (
            page,
            "200 OK",
            json!({"activities": [], "nextPageToken": next}).to_string(),
        )
    };
    let (client, server) = activity_client(vec![
        empty_page(None, "duplicate"),
        empty_page(Some("duplicate"), "duplicate"),
        empty_page(None, "page-2"),
        empty_page(Some("page-2"), "page-3"),
        empty_page(Some("page-3"), "page-4"),
        empty_page(Some("page-4"), "unused"),
        empty_page(None, ""),
    ])
    .await;
    for _ in 0..3 {
        assert!(client
            .recent_activity("file-id", false)
            .await
            .unwrap()
            .is_empty());
    }
    server.await.unwrap();
}

#[tokio::test]
async fn drive_activity_distinguishes_consent_disabled_api_and_unavailable_responses() {
    let (client, server) = activity_client(vec![
        (None, "401 Unauthorized", "{}".into()),
        (
            None,
            "403 Forbidden",
            json!({"error":{"errors":[{"reason":"accessNotConfigured"}]}}).to_string(),
        ),
        (None, "403 Forbidden", "not-json".into()),
        (None, "404 Not Found", "{}".into()),
        (None, "200 OK", "not-json".into()),
    ])
    .await;
    assert_eq!(
        client.recent_activity("../invalid-id", false).await,
        Err(ActivityError::Unavailable)
    );
    for expected in [
        ActivityError::ConsentRequired,
        ActivityError::ApiDisabled,
        ActivityError::Unavailable,
        ActivityError::Unavailable,
        ActivityError::Unavailable,
    ] {
        assert_eq!(
            client.recent_activity("file-id", false).await,
            Err(expected)
        );
    }
    server.await.unwrap();
    assert_eq!(
        client.recent_activity("file-id", false).await,
        Err(ActivityError::Unavailable)
    );
}

#[path = "inspector/activity_pages.rs"]
mod activity_pages;

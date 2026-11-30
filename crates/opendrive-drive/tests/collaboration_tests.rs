//! Collaboration requests against a small HTTP fixture.

use opendrive_drive::{DriveClient, DriveError, ShareRole};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[tokio::test]
async fn reads_details_and_revisions_and_creates_user_permissions() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/drive/v3", listener.local_addr().unwrap());
    let fixture = tokio::spawn(async move {
        let revisions = json!({"revisions": [{"id": "rev-2", "modifiedTime": "2026-11-28T00:00:00Z",
            "lastModifyingUser": {"displayName": "Editor"}, "size": "6", "keepForever": true}],
            "nextPageToken": "next"});
        let details = json!({"id": "f1", "name": "Notes", "mimeType": "text/plain",
            "description": "sample", "webViewLink": "https://drive.google.com/open?id=f1&resourcekey=r",
            "owners": [{"displayName": "Owner", "emailAddress": "owner@example.com",
                        "photoLink": "https://lh3.googleusercontent.com/avatar"}],
            "capabilities": {"canShare": true}});
        for (method, resource, response) in [
            ("GET", "/drive/v3/files/f1", details),
            ("GET", "/drive/v3/files/f1/revisions", revisions),
            (
                "POST",
                "/drive/v3/files/f1/permissions",
                json!({"id": "perm-1"}),
            ),
        ] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let request = line.split_whitespace().nth(1).unwrap();
            let (path, query) = request.split_once('?').unwrap();
            assert_eq!(line.split_whitespace().next(), Some(method));
            assert_eq!(path, resource);
            if resource.ends_with("revisions") {
                assert!(query.contains("pageToken=previous"));
                assert!(query.contains("nextPageToken"));
            } else {
                assert!(query.contains("supportsAllDrives=true"));
            }
            let mut length = 0;
            let mut authorization = false;
            loop {
                line.clear();
                reader.read_line(&mut line).await.unwrap();
                if line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(value) = lower.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                authorization |= lower.trim() == "authorization: bearer test-token";
            }
            assert!(authorization);
            if method == "POST" {
                let mut body = vec![0; length];
                reader.read_exact(&mut body).await.unwrap();
                assert_eq!(
                    serde_json::from_slice::<Value>(&body).unwrap(),
                    json!({"type": "user", "role": "commenter", "emailAddress": "team@example.com"})
                );
            }
            let body = response.to_string();
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        }
    });
    let drive = DriveClient::with_base_urls("test-token".into(), &base, &base);
    let details = drive.file_details("f1").await.unwrap();
    assert!(details.capabilities.can_share);
    assert_eq!(
        details.owners[0].email_address.as_deref(),
        Some("owner@example.com")
    );
    assert!(details.web_view_link.unwrap().ends_with("&resourcekey=r"));
    let revisions = drive.list_revisions("f1", Some("previous")).await.unwrap();
    assert_eq!(revisions.next_page_token.as_deref(), Some("next"));
    assert_eq!(revisions.revisions[0].id, "rev-2");
    assert!(revisions.revisions[0].keep_forever);
    drive
        .share_with_user("f1", "team@example.com", ShareRole::Commenter)
        .await
        .unwrap();
    fixture.await.unwrap();

    assert!(matches!(
        drive.file_details("file/other").await,
        Err(DriveError::Other(_))
    ));
}

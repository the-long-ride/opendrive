use opendrive_drive::{DriveClient, DriveError, PreviewKind};
use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
use std::io::ErrorKind;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[tokio::test]
async fn image_preview_returns_the_full_payload_at_the_size_limit() {
    let fake = Arc::new(FakeDrive::new());
    let mut content = vec![0x9a; PreviewKind::IMAGE_BYTE_LIMIT];
    content[0] = 0x1a;
    *content.last_mut().unwrap() = 0x5e;
    fake.add_file(FakeFile {
        id: "photo".into(),
        name: "photo.png".into(),
        mime_type: "image/png".into(),
        size: content.len() as u64,
        content: content.clone(),
        ..Default::default()
    });
    let (addr, server) = FakeDriveServer::start(fake).await;
    let base = format!("http://{addr}/drive/v3");
    let drive = DriveClient::with_base_urls("token".into(), &base, &base);

    let preview = drive
        .preview_file_bytes("photo", PreviewKind::Image)
        .await
        .unwrap();
    assert_eq!(preview, content);
    server.abort();
}

#[tokio::test]
async fn image_preview_rejects_oversized_declared_and_streamed_responses() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let oversized = PreviewKind::IMAGE_BYTE_LIMIT + 1;
        for (header, chunks) in [
            (format!("Content-Length: {oversized}"), false),
            ("Transfer-Encoding: chunked".into(), true),
        ] {
            let (stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            reader.read_line(&mut request).await.unwrap();
            assert!(request.starts_with("GET /files/photo?alt=media&"));
            let mut range = String::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("range:") {
                    range = value.trim().into();
                }
            }
            assert_eq!(
                range,
                format!("bytes=0-{}", PreviewKind::IMAGE_BYTE_LIMIT - 1)
            );
            let stream = reader.get_mut();
            stream
                .write_all(
                    format!("HTTP/1.1 200 OK\r\n{header}\r\nConnection: close\r\n\r\n").as_bytes(),
                )
                .await
                .unwrap();
            if chunks {
                stream
                    .write_all(format!("{oversized:x}\r\n").as_bytes())
                    .await
                    .unwrap();
                let body = vec![b'x'; oversized];
                let sent = async {
                    stream.write_all(&body).await?;
                    stream.write_all(b"\r\n0\r\n\r\n").await
                }
                .await;
                if let Err(error) = sent {
                    assert!(
                        matches!(
                            error.kind(),
                            ErrorKind::ConnectionReset | ErrorKind::BrokenPipe
                        ),
                        "{error}"
                    );
                }
            }
        }
    });
    let drive = DriveClient::with_base_urls("token".into(), &base, &base);
    for _ in 0..2 {
        assert!(matches!(
            drive.preview_file_bytes("photo", PreviewKind::Image).await,
            Err(DriveError::Other(message)) if message == "Preview image is too large"
        ));
    }
    server.await.unwrap();
}

#[tokio::test]
async fn image_preview_hides_the_request_url_when_the_response_body_is_truncated() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(stream);
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        reader
            .get_mut()
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\nshort")
            .await
            .unwrap();
    });
    let drive = DriveClient::with_base_urls("token".into(), &base, &base);
    assert!(matches!(
        drive.preview_file_bytes("private-photo", PreviewKind::Image).await,
        Err(DriveError::Http(message)) if !message.contains("private-photo")
    ));
    server.await.unwrap();
}

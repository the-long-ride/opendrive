//! Font import failures must not leave partial files or replace directories.

use opendrive_app::runtime::font_import::{
    import_font_from_url_with_policy, import_google_font_family, import_local_font_file,
};
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn font_bytes() -> Vec<u8> {
    eframe::egui::FontDefinitions::default()
        .font_data
        .values()
        .next()
        .unwrap()
        .font
        .as_ref()
        .as_ref()
        .to_vec()
}

#[test]
fn local_font_import_reports_missing_files_and_unwritable_destinations() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source.ttf");
    let fonts = root.path().join("fonts");
    assert!(import_local_font_file(&source, &fonts).is_err());
    std::fs::write(&source, font_bytes()).unwrap();
    std::fs::write(&fonts, b"blocker").unwrap();
    assert!(import_local_font_file(&source, &fonts).is_err());
    assert_eq!(std::fs::read(&fonts).unwrap(), b"blocker");

    std::fs::remove_file(&fonts).unwrap();
    let (_, dest) = import_local_font_file(&source, &fonts).unwrap();
    std::fs::remove_file(&dest).unwrap();
    std::fs::create_dir(&dest).unwrap();
    assert!(import_local_font_file(&source, &fonts).is_err());
    assert!(dest.is_dir());
}

fn assert_remote_failure(
    fonts: &Path,
    google_family: bool,
    responses: impl FnOnce(std::net::SocketAddr) -> Vec<String>,
    expected: &str,
) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let responses = responses(addr);
    let server = runtime.spawn(async move {
        for response in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request).await.unwrap();
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let url = format!("http://{addr}/font.css");
    let result = if google_family {
        import_google_font_family("Example Font", &url, fonts)
    } else {
        import_font_from_url_with_policy(&url, fonts, false)
    };
    let error = result.unwrap_err();
    assert!(error.contains(expected), "{error}");
    assert!(!fonts.exists());
    server.abort();
}

fn response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn css_import_reports_missing_font_links_and_failed_secondary_downloads() {
    let root = tempfile::tempdir().unwrap();
    let fonts = root.path().join("fonts");
    for google_family in [false, true] {
        assert_remote_failure(
            &fonts,
            google_family,
            |_| vec![response("200 OK", "text/css", "/* no downloadable font */")],
            if google_family {
                "No downloadable"
            } else {
                "CSS URL contains no downloadable"
            },
        );
        assert_remote_failure(
            &fonts,
            google_family,
            |addr| {
                vec![
                    response(
                        "200 OK",
                        "text/css",
                        &format!("@font-face {{ src: url(http://{addr}/font.ttf); }}"),
                    ),
                    response("403 Forbidden", "text/plain", ""),
                ]
            },
            "HTTP 403",
        );
    }
}

#[test]
fn invalid_font_urls_and_truncated_responses_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let fonts = root.path().join("fonts");
    let error = import_font_from_url_with_policy("not a URL", &fonts, false).unwrap_err();
    assert!(error.contains("Invalid font URL"));
    assert_remote_failure(
        &fonts,
        false,
        |_| vec!["HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nx".into()],
        "body",
    );
}

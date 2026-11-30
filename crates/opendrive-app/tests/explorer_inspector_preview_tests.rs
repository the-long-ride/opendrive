mod common_auth_helpers;
mod support;

use eframe::egui::{self, Pos2, RawInput, Rect, Shape, TextureId, Vec2};
use image::{ImageFormat, Rgba, RgbaImage};
use opendrive_app::desktop::{ControlCenterApp, UiAction};
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::{AppCommand, Settings};
use opendrive_drive::DriveClient;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn frame(ctx: &egui::Context, app: &mut ControlCenterApp) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1420.0, 740.0))),
            ..Default::default()
        },
        |ui| app.render_root(ui),
    );
    output.textures_delta.clear();
    output
}

fn paints_image(shape: &Shape, texture_id: TextureId) -> bool {
    match shape {
        Shape::Mesh(mesh) => mesh.texture_id == texture_id,
        Shape::Rect(rect) => rect
            .brush
            .as_ref()
            .is_some_and(|brush| brush.fill_texture_id == texture_id),
        Shape::Vec(shapes) => shapes.iter().any(|shape| paints_image(shape, texture_id)),
        _ => false,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_displays_bounded_image_previews_and_clears_them_on_selection_change() {
    let mut png = Vec::new();
    RgbaImage::from_pixel(640, 480, Rgba([78, 142, 99, 255]))
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    let fake = support::seed_drive(
        &[
            ("photo", "photo.png", "image/png", "root", &png),
            (
                "damaged",
                "damaged.png",
                "image/png",
                "root",
                b"invalid image",
            ),
        ],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(fake).await;
    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), engine.clone(), None);
    let account = support::add_acct(&bridge, &engine, "Preview test", addr, 0, 1024);
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "photo.png");
    let photo = support::eid(&app, account, "photo.png");
    let damaged = support::eid(&app, account, "damaged.png");
    app.apply_action(UiAction::ExplorerSelectEntry(Some(photo)));

    let deadline = Instant::now() + Duration::from_secs(5);
    let texture_id = loop {
        let out = frame(&ctx, &mut app);
        let texture_id = ctx
            .tex_manager()
            .read()
            .allocated()
            .find(|(_, texture)| texture.name == "explorer-preview")
            .map(|(id, texture)| {
                assert_eq!(texture.size, [640, 480]);
                *id
            });
        if let Some(id) = texture_id {
            assert!(out
                .shapes
                .iter()
                .any(|shape| paints_image(&shape.shape, id)));
            assert!(support::inspector::has_inspector_name(
                &support::collect(&out.shapes),
                "photo.png"
            ));
            break id;
        }
        assert!(Instant::now() < deadline, "image preview never rendered");
        std::thread::sleep(Duration::from_millis(10));
    };

    app.apply_action(UiAction::ExplorerSelectEntry(Some(damaged)));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let out = frame(&ctx, &mut app);
        assert!(!out
            .shapes
            .iter()
            .any(|shape| paints_image(&shape.shape, texture_id)));
        let labels = support::collect(&out.shapes);
        if support::inspector::has_inspector_name(&labels, "damaged.png")
            && support::has(&labels, "Preview unavailable")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "damaged image fallback never rendered"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn explorer_keeps_details_visible_when_drive_activity_needs_new_consent_or_is_unavailable() {
    use axum::{http::StatusCode, routing::post, Router};
    use serde_json::Value;

    let fake = support::seed_drive(
        &[
            (
                "consent",
                "consent.txt",
                "text/plain",
                "root",
                b"Consent file",
            ),
            (
                "disabled",
                "disabled.txt",
                "text/plain",
                "root",
                b"API disabled file",
            ),
            (
                "unavailable",
                "unavailable.txt",
                "text/plain",
                "root",
                b"Unavailable file",
            ),
            (
                "folder",
                "Work files",
                "application/vnd.google-apps.folder",
                "root",
                b"",
            ),
        ],
        0,
        1024,
    );
    let (addr, server) = FakeDriveServer::start(fake).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let activity_addr = listener.local_addr().unwrap();
    let activity_server = tokio::spawn(async move {
        let router = Router::new().route(
            "/activity:query",
            post(|body: String| async move {
                let request: Value = serde_json::from_str(&body).unwrap();
                if request["ancestorName"] == "items/folder" {
                    return (StatusCode::OK, r#"{"activities":[]}"#);
                }
                match request["itemName"].as_str().unwrap() {
                    "items/consent" => (StatusCode::UNAUTHORIZED, "{}"),
                    "items/disabled" => (
                        StatusCode::FORBIDDEN,
                        r#"{"error":{"details":[{"reason":"SERVICE_DISABLED"}]}}"#,
                    ),
                    "items/unavailable" => (StatusCode::NOT_FOUND, "{}"),
                    other => panic!("unexpected Activity query for {other}"),
                }
            }),
        );
        axum::serve(listener, router).await.unwrap();
    });

    let engine = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (bridge, _) = Bridge::new_with_engine(Settings::default(), engine.clone(), None);
    let account = support::add_acct(&bridge, &engine, "Activity test", addr, 0, 1024);
    let base = format!("http://{addr}/drive/v3");
    engine.set_drive_client(
        account,
        DriveClient::with_base_urls("activity-token".into(), &base, &base)
            .with_activity_endpoint(format!("http://{activity_addr}/activity:query")),
    );
    let mut settings = bridge.state_snapshot().settings;
    settings.explorer_activity_accounts.insert(account);
    bridge.handle_blocking(AppCommand::UpdateSettings(settings));
    let mut app = ControlCenterApp::new(bridge);
    let ctx = egui::Context::default();
    app.apply_action(UiAction::OpenExplorer(account.to_string()));
    support::wait_entry(&ctx, &mut app, account, "consent.txt");

    for (name, text, activity) in [
        ("consent.txt", "Consent file", "Authorize Drive Activity"),
        (
            "disabled.txt",
            "API disabled file",
            "Enable the Drive Activity API in your Google Cloud project, then refresh.",
        ),
        (
            "unavailable.txt",
            "Unavailable file",
            "Drive Activity is unavailable for this item.",
        ),
    ] {
        let node = support::eid(&app, account, name);
        app.apply_action(UiAction::ExplorerSelectEntry(Some(node)));
        wait_for_inspector_labels(&ctx, &mut app, name, &[text, activity]);
    }

    let folder = support::eid(&app, account, "Work files");
    app.apply_action(UiAction::ExplorerNavigateNode(folder));
    app.apply_action(UiAction::ExplorerSelectEntry(None));
    wait_for_inspector_labels(&ctx, &mut app, "Work files", &["No recent activity."]);
    activity_server.abort();
    server.abort();
}

fn wait_for_inspector_labels(
    ctx: &egui::Context,
    app: &mut ControlCenterApp,
    name: &str,
    expected: &[&str],
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let labels = support::collect(&frame(ctx, app).shapes);
        if support::inspector::has_inspector_name(&labels, name)
            && expected.iter().all(|label| support::has(&labels, label))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing inspector labels from {expected:?}: {labels:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

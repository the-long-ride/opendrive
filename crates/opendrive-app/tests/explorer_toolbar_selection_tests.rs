mod common_auth_helpers;
mod support;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use opendrive_app::desktop::{ControlCenterApp, ExplorerViewMode, UiAction};
use opendrive_app::runtime::auth_runner::AuthEndpoints;
use opendrive_app::runtime::bridge::Bridge;
use opendrive_core::Settings;
use opendrive_fake_drive::FakeDriveServer;
use opendrive_store::Store;
use opendrive_sync::SyncEngine;
use std::sync::Arc;
use support::{add_acct, eid, has, seed_drive, text_pos, wait_entry};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn double_click_opens_folder_and_file_without_layout_shift() {
    let tmp = std::env::temp_dir().join(format!("od-exp-dbl-{}", Uuid::new_v4()));
    let (cfg, data, mnt) = (tmp.join("cfg"), tmp.join("data"), tmp.join("mnt"));
    std::fs::create_dir_all(&cfg).unwrap();
    let account_mount = mnt.join("Alpha");
    std::fs::create_dir_all(&account_mount).unwrap();
    let drive = seed_drive(
        &[
            (
                "d-proj",
                "Projects",
                "application/vnd.google-apps.folder",
                "root",
                &[],
            ),
            ("f-proj", "proj.txt", "text/plain", "d-proj", b"p1"),
            ("f-root-other", "z-other.txt", "text/plain", "root", b"r2"),
            ("f-proj-other", "z-other.txt", "text/plain", "d-proj", b"p2"),
        ],
        512,
        4096,
    );
    let (addr, drive_h) = FakeDriveServer::start(Arc::clone(&drive)).await;
    let eng = Arc::new(SyncEngine::new(Store::open_in_memory().unwrap()));
    let (br, _rx) = Bridge::new_with_engine(Settings::default(), Arc::clone(&eng), Some(cfg));
    let mm = opendrive_app::runtime::mount_manager::MountManager::new_null().with_mount_root(mnt);
    let bridge = br.with_data_dir(data).with_mount_manager(Arc::new(mm));
    let a_id = add_acct(&bridge, &eng, "Alpha", addr, 512, 4096);
    tokio::task::block_in_place(|| support::sync_test_mounts(&bridge));
    assert!(bridge.mounts().is_account_mounted(a_id));
    let launched = Arc::new(std::sync::Mutex::new(Vec::new()));
    let lc = Arc::clone(&launched);
    let endpoints = AuthEndpoints {
        item_launcher: Arc::new(move |app, tgt| {
            lc.lock()
                .unwrap()
                .push((app.map(str::to_string), tgt.to_string()));
            Ok(())
        }),
        ..Default::default()
    };
    let mut app = ControlCenterApp::with_auth_endpoints(bridge, endpoints);
    let ctx = egui::Context::default();
    let run_at = |app: &mut ControlCenterApp, width: f32, t: f64, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 720.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| app.render_root(ui));
        out.textures_delta.clear();
        out.shapes
    };
    let click_sequence =
        |app: &mut ControlCenterApp, width: f32, pos: Pos2, time: f64, presses: &[f64]| {
            for offset in presses {
                for (dt, pressed) in [(0.0, true), (0.02, false)] {
                    let button = Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    run_at(
                        app,
                        width,
                        time + offset + dt,
                        vec![Event::PointerMoved(pos), button],
                    );
                }
            }
        };

    app.apply_action(UiAction::OpenExplorer(a_id.to_string()));
    wait_entry(&ctx, &mut app, a_id, "Projects");
    let idle = run_at(&mut app, 1600.0, 0.5, Vec::new());
    app.explorer.inc_busy(a_id);
    let syncing = run_at(&mut app, 1600.0, 0.6, Vec::new());
    app.explorer.dec_busy(a_id);
    for label in ["Open", "Sync", "Projects"] {
        assert_eq!(text_pos(&idle, label), text_pos(&syncing, label));
    }
    let assert_stable = |app: &mut ControlCenterApp, width, name: &str, time: f64| {
        let id = eid(app, a_id, name);
        let baseline = run_at(app, width, time, Vec::new());
        let pos = text_pos(&baseline, name);
        let expected_overflow = width < 1000.0;
        for (dt, action) in [
            (0.01, UiAction::ExplorerSelectEntry(Some(id))),
            (0.02, UiAction::ExplorerSelectAll),
            (0.03, UiAction::ExplorerSelectEntry(None)),
        ] {
            app.apply_action(action);
            let current = run_at(app, width, time + dt, Vec::new());
            assert_eq!(text_pos(&current, name), pos);
            let labels = support::collect(&current);
            assert!(has(&labels, "Open") && has(&labels, "Sync"));
            assert_eq!(has(&labels, "More"), expected_overflow);
            assert_eq!(has(&labels, "Copy"), !expected_overflow);
        }
        assert_eq!(has(&support::collect(&baseline), "More"), expected_overflow);
        pos
    };
    for (i, (width, view)) in [
        (880.0, ExplorerViewMode::List),
        (880.0, ExplorerViewMode::Grid),
        (1680.0, ExplorerViewMode::List),
        (1680.0, ExplorerViewMode::Grid),
    ]
    .into_iter()
    .enumerate()
    {
        let time = 1.0 + i as f64 * 2.0;
        app.apply_action(UiAction::ExplorerNavigateBreadcrumb(0));
        app.apply_action(UiAction::ExplorerSetViewMode(view));
        wait_entry(&ctx, &mut app, a_id, "Projects");
        let folder = assert_stable(&mut app, width, "Projects", time - 0.1);
        click_sequence(&mut app, width, folder, time, &[0.0, 0.12]);
        wait_entry(&ctx, &mut app, a_id, "proj.txt");
        let file = assert_stable(&mut app, width, "proj.txt", time + 0.9);
        click_sequence(&mut app, width, file, time + 1.0, &[0.0, 0.12]);
        support::wait_until(&ctx, &mut app, |a| {
            !a.explorer.is_busy(a_id) && launched.lock().unwrap().len() == i + 1
        });
    }

    // A very narrow logical viewport can occur when the window is zoomed in.
    let selected = run_at(&mut app, 320.0, 8.9, Vec::new());
    let labels = support::collect(&selected);
    assert!(["Open", "Sync", "More"]
        .iter()
        .all(|label| has(&labels, label)));
    assert!(!has(&labels, "1 selected"));
    let before_clear = text_pos(&selected, "proj.txt");
    click_sequence(&mut app, 320.0, text_pos(&selected, "More"), 9.0, &[0.0]);
    let menu = run_at(&mut app, 320.0, 9.1, Vec::new());
    click_sequence(
        &mut app,
        320.0,
        text_pos(&menu, "Clear Selection"),
        9.2,
        &[0.0],
    );
    let cleared = run_at(&mut app, 320.0, 9.3, Vec::new());
    assert!(app.explorer.sessions[&a_id].selected_ids.is_empty());
    assert_eq!(text_pos(&cleared, "proj.txt"), before_clear);

    let downloaded = account_mount.join("Projects").join("proj.txt");
    assert!(launched
        .lock()
        .unwrap()
        .iter()
        .all(|(_, path)| { std::path::Path::new(path) == downloaded }));
    assert_eq!(std::fs::read(&downloaded).unwrap(), b"p1");
    drop(app);
    drive_h.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}

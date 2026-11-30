//! Browser surface and its real or virtual scope content.

use super::items::{render_items_pane, ItemsPaneConfig};
use super::selection::handle_explorer_shortcuts;
use super::toolbar::render_explorer_toolbar;
use super::{cache, favorites_ui, inspector_ui, local_files, trash_ui, ExplorerScope};
use crate::design::theme::ThemePalette;
use crate::desktop::{ControlCenterApp, UiAction};
use eframe::egui::{self, Vec2};

pub(super) fn render_main_pane(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    app: &mut ControlCenterApp,
    actions: &mut Vec<UiAction>,
) {
    let active_id = app.explorer.active_account_id;
    let active_acct =
        active_id.and_then(|id| app.state.accounts.iter().find(|a| a.id == id).cloned());
    let can_write = active_acct.as_ref().is_some_and(|a| !a.read_only);
    let overlay_open = app.settings_open
        || app.guide_open
        || app.drawer_open
        || app.support_open
        || app.available_release.is_some()
        || app.explorer.modal.is_some();
    handle_explorer_shortcuts(ui.ctx(), &app.explorer, can_write, overlay_open, actions);
    let controls = app.explorer.navigation_controls();
    if !overlay_open && !egui::Popup::is_any_open(ui.ctx()) {
        actions.extend(super::scope_nav::navigation_shortcut(ui.ctx(), controls));
        if let Some(account) = active_acct.as_ref() {
            if ui.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::F5,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                            ..
                        }
                    )
                })
            }) {
                let scope = app.explorer.active_session().map(|session| session.scope);
                actions.extend(match scope {
                    Some(ExplorerScope::Favorites) => Some(UiAction::Favorites(
                        super::favorites::FavoriteAction::Refresh,
                    )),
                    Some(ExplorerScope::Trash)
                        if app
                            .explorer
                            .trash
                            .get(&account.id)
                            .is_some_and(|view| view.changing) =>
                    {
                        None
                    }
                    Some(ExplorerScope::Trash) => {
                        Some(UiAction::Trash(super::trash::TrashAction::Refresh))
                    }
                    _ => Some(UiAction::ExplorerRefresh),
                });
            }
        }
    }
    if let Some(account) = active_acct.as_ref() {
        match app.explorer.active_session().map(|s| s.scope) {
            Some(ExplorerScope::Favorites) => {
                let view = app.explorer.favorites.entry(account.id).or_default();
                ui.push_id(("favorites", account.id), |ui| {
                    favorites_ui::render_favorites(ui, pal, view, controls, actions);
                });
                return;
            }
            Some(ExplorerScope::Trash) => {
                let view = app.explorer.trash.entry(account.id).or_default();
                ui.push_id(("trash", account.id), |ui| {
                    trash_ui::render_trash(ui, pal, view, !account.read_only, controls, actions);
                });
                return;
            }
            _ => {}
        }
    }
    let is_busy = active_id.is_some_and(|id| app.explorer.is_busy(id));
    let folder = app.explorer.active_account_and_folder();
    let is_listing = active_id.is_some_and(|id| {
        app.explorer
            .is_listing(id, folder.map(|(_, folder_id)| folder_id))
    });
    let view_mode = app.explorer.view_mode;
    let clipboard = app.explorer.clipboard.clone();
    let mut session = active_id.and_then(|id| app.explorer.sessions.get_mut(&id));
    render_explorer_toolbar(
        ui,
        pal,
        active_acct.as_ref(),
        session.as_deref_mut(),
        clipboard.as_ref(),
        (view_mode, is_busy, controls),
        actions,
    );
    ui.add_space(6.0);
    let div_rect = ui.allocate_space(Vec2::new(ui.available_width(), 1.5)).1;
    ui.painter().rect_filled(div_rect, 0.0, pal.card_border);
    ui.add_space(6.0);
    let local_files = app.explorer.local_files.files_for(folder);
    let search = session.as_ref().map_or("", |s| s.search_query.as_str());
    let loaded = session.as_ref().is_some_and(|s| s.loaded);
    let mut browser = |ui: &mut egui::Ui, actions: &mut Vec<UiAction>| {
        let local_files = local_files::render_local_files(
            ui,
            pal,
            local_files,
            search,
            can_write && loaded && !is_busy,
            actions,
        );
        if active_acct.is_some() && !loaded {
            cache::render_listing_status(ui, pal, is_listing);
            return;
        }
        render_items_pane(
            ui,
            pal,
            active_acct.as_ref(),
            session.as_deref(),
            clipboard.as_ref(),
            ItemsPaneConfig {
                view_mode,
                active_id,
                last_click: &mut app.explorer.last_item_click,
                local_files,
            },
            actions,
        );
    };
    if app.state.settings.explorer_details_panel {
        inspector_ui::render_inspected_browser(
            ui,
            pal,
            &mut app.explorer.inspector,
            actions,
            browser,
        );
    } else {
        browser(ui, actions);
    }
}

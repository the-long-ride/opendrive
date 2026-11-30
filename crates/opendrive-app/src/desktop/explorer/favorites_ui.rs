//! Native Favorites browser and virtual folder editor.

pub(super) use super::favorite_editor::render_editor;
use super::favorites::FavoriteAction as Action;
use super::favorites_view::FavoritesView;
use super::file_ops_ui::{render_popup_menu_items, PopupMenuItem};
use super::scope_list::{row_gesture, RowGesture, ScopeList, ScopeRow};
use super::scope_nav::render_scope_selector;
use super::ExplorerScope;
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{menu_dropdown_button, pill_button, ButtonVariant, IconKind};
use crate::desktop::UiAction;
use eframe::egui::{self, RichText};
use opendrive_core::UiLanguage;
use opendrive_store::FavoriteId;

fn favorite_menu(id: FavoriteId, locale: UiLanguage) -> [PopupMenuItem<'static>; 3] {
    [
        PopupMenuItem::def(
            IconKind::Edit,
            translate(locale, "Rename"),
            UiAction::Favorites(Action::Rename(id)),
        ),
        PopupMenuItem::def(
            IconKind::MoveRight,
            translate(locale, "Move"),
            UiAction::Favorites(Action::Move(id)),
        ),
        PopupMenuItem::new(
            IconKind::Trash,
            translate(locale, "Remove"),
            ButtonVariant::Danger,
            true,
            UiAction::Favorites(Action::Remove(id)),
        ),
    ]
}

fn group_menu(locale: UiLanguage) -> [PopupMenuItem<'static>; 2] {
    [
        PopupMenuItem::def(
            IconKind::MoveRight,
            translate(locale, "Move"),
            UiAction::Favorites(Action::MoveSelected),
        ),
        PopupMenuItem::new(
            IconKind::Trash,
            translate(locale, "Remove"),
            ButtonVariant::Danger,
            true,
            UiAction::Favorites(Action::RemoveSelected),
        ),
    ]
}

pub(super) fn render_favorites(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    view: &FavoritesView,
    controls: super::navigation::Controls,
    actions: &mut Vec<UiAction>,
) {
    let locale = language(ui.ctx());
    let tr = |text| translate(locale, text);
    super::scope_nav::navigation_row(ui, pal, controls, actions, |ui, actions| {
        render_scope_selector(
            ui,
            pal,
            ExplorerScope::Favorites,
            view.folder.is_none(),
            true,
            actions,
        );
        if let Some(folder) = view.folder {
            if ui.button(tr("Root")).clicked() {
                actions.push(UiAction::Favorites(Action::Navigate(None)));
            }
            for crumb in view.breadcrumbs(folder) {
                if ui.button(&crumb.name).clicked() {
                    actions.push(UiAction::Favorites(Action::Navigate(Some(crumb.id))));
                }
            }
        }
    });
    ui.add_space(8.0);
    let selected = view.selection.single().copied();
    let selected_count = view.selection.ids.len();
    ui.horizontal_wrapped(|ui| {
        if pill_button(
            ui,
            pal,
            Some(IconKind::Plus),
            tr("New Folder"),
            ButtonVariant::Primary,
            true,
            true,
        ) {
            actions.push(UiAction::Favorites(Action::NewFolder));
        }
        if pill_button(
            ui,
            pal,
            Some(IconKind::Refresh),
            tr("Refresh"),
            ButtonVariant::Default,
            true,
            true,
        ) {
            actions.push(UiAction::Favorites(Action::Refresh));
        }
        if pill_button(
            ui,
            pal,
            Some(IconKind::External),
            tr("Open"),
            ButtonVariant::Primary,
            true,
            selected.is_some(),
        ) {
            actions.extend(selected.map(|id| UiAction::Favorites(Action::Open(id))));
        }
        let more = menu_dropdown_button(
            ui,
            pal,
            None,
            tr("More"),
            ButtonVariant::Default,
            selected_count != 0,
        );
        if selected_count != 0 {
            egui::Popup::menu(&more).show(|ui| {
                if let Some(id) = selected {
                    render_popup_menu_items(ui, pal, &favorite_menu(id, locale), actions);
                } else {
                    render_popup_menu_items(ui, pal, &group_menu(locale), actions);
                }
            });
        }
    });
    ui.separator();
    if let Some(error) = &view.error {
        ui.label(RichText::new(error).color(pal.accent_coral));
    }
    if view.visible_items().next().is_none() {
        ui.label(tr(
            "No favorites here. Add a Drive shortcut or create a folder.",
        ));
        return;
    }
    let count = view.visible_items().count();
    let select_all_clicked = ScopeList::show(
        ui,
        pal,
        view.folder,
        (tr("Type"), 240.0),
        None,
        (selected_count, count, true),
        |ui, list| {
            for item in view.visible_items() {
                let (icon, detail) = if item.is_folder() {
                    ((IconKind::Folder, pal.accent_blue), tr("Folder"))
                } else {
                    ((IconKind::Link, pal.pop_cyan), tr("Shortcut"))
                };
                let row = ScopeRow {
                    name: &item.name,
                    icon,
                    detail,
                    trailing: "",
                };
                let selected = view.selection.ids.contains(&item.id);
                let (response, checkbox) = list.row(ui, pal, item.id, row, selected);
                if let Some(gesture) = row_gesture(&response, selected, checkbox) {
                    actions.push(UiAction::Favorites(match gesture {
                        RowGesture::Select => Action::Select(Some(item.id)),
                        RowGesture::Toggle => Action::Toggle(item.id),
                        RowGesture::Range(additive) => Action::SelectRange(item.id, additive),
                        RowGesture::Open => Action::Open(item.id),
                    }));
                }
                response.context_menu(|ui| {
                    if selected && selected_count > 1 {
                        render_popup_menu_items(ui, pal, &group_menu(locale), actions);
                        return;
                    }
                    let open = PopupMenuItem::def(
                        IconKind::External,
                        tr("Open"),
                        UiAction::Favorites(Action::Open(item.id)),
                    );
                    let [rename, move_item, remove] = favorite_menu(item.id, locale);
                    render_popup_menu_items(ui, pal, &[open, rename, move_item, remove], actions);
                });
            }
            if list.background_clicked(ui) && selected_count != 0 {
                actions.push(UiAction::Favorites(Action::Select(None)));
            }
        },
    );
    if select_all_clicked {
        actions.push(UiAction::Favorites(if selected_count == count {
            Action::Select(None)
        } else {
            Action::SelectAll
        }));
    }
}

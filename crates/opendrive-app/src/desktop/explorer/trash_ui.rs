//! Native Google Drive Trash browser and permanent-deletion confirmation.

use super::file_ops_ui::{render_popup_menu_items, PopupMenuItem};
use super::item_visuals::media_icon;
use super::scope_list::{row_gesture, RowGesture, ScopeList, ScopeRow};
use super::scope_nav::render_scope_selector;
use super::trash::{can_restore, is_folder, TrashAction as Action, TrashView};
pub(super) use super::trash_confirmation::render_trash_confirmation;
use super::ExplorerScope;
use crate::design::formatters::format_bytes;
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{pill_button, ButtonVariant, IconKind};
use crate::desktop::UiAction;
use eframe::egui::{self, RichText};
use opendrive_core::classify_media_kind;
use opendrive_drive::DriveFileDetails;

#[cfg(test)]
#[path = "trash_ui_tests.rs"]
mod tests;

fn render_trash_menu(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    file: &DriveFileDetails,
    writable: bool,
    batch: Option<(bool, bool)>,
    actions: &mut Vec<UiAction>,
) {
    let locale = language(ui.ctx());
    let tr = |text| translate(locale, text);
    let mut items = Vec::new();
    if is_folder(file) && batch.is_none() {
        items.push(PopupMenuItem::def(
            IconKind::Folder,
            tr("Open"),
            UiAction::Trash(Action::OpenFolder(file.id.clone())),
        ));
    }
    if writable {
        let (can_restore, can_delete, restore, delete) =
            if let Some((can_restore, can_delete)) = batch {
                (
                    can_restore,
                    can_delete,
                    Action::RestoreSelected,
                    Action::RequestDeleteSelected,
                )
            } else {
                (
                    can_restore(file),
                    file.capabilities.can_delete,
                    Action::Restore(file.id.clone()),
                    Action::RequestDelete(file.id.clone()),
                )
            };
        items.push(PopupMenuItem::new(
            IconKind::Restore,
            tr("Restore"),
            ButtonVariant::Default,
            can_restore,
            UiAction::Trash(restore),
        ));
        items.push(PopupMenuItem::new(
            IconKind::Trash,
            tr("Delete Permanently"),
            ButtonVariant::Danger,
            can_delete,
            UiAction::Trash(delete),
        ));
    }
    render_popup_menu_items(ui, pal, &items, actions);
}

pub(super) fn render_trash(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    view: &TrashView,
    writable: bool,
    controls: super::navigation::Controls,
    actions: &mut Vec<UiAction>,
) {
    let locale = language(ui.ctx());
    let tr = |text| translate(locale, text);
    super::scope_nav::navigation_row(ui, pal, controls, actions, |ui, actions| {
        render_scope_selector(
            ui,
            pal,
            ExplorerScope::Trash,
            view.crumbs.is_empty(),
            true,
            actions,
        );
        if !view.crumbs.is_empty() {
            if ui.button(tr("Root")).clicked() {
                actions.push(UiAction::Trash(Action::Navigate(0)));
            }
            for (index, (_, name)) in view.crumbs.iter().enumerate() {
                if ui.button(name).clicked() {
                    actions.push(UiAction::Trash(Action::Navigate(index + 1)));
                }
            }
        }
    });
    ui.add_space(8.0);
    let selected_count = view.selection.ids.len();
    let selected = view
        .selection
        .single()
        .and_then(|id| view.items.iter().find(|file| &file.id == id));
    let can_restore_selection =
        selected_count != 0 && !view.changing && view.selected_files().all(can_restore);
    let can_delete_selection = selected_count != 0
        && !view.changing
        && view
            .selected_files()
            .all(|file| file.capabilities.can_delete);
    ui.horizontal_wrapped(|ui| {
        if pill_button(
            ui,
            pal,
            Some(IconKind::Refresh),
            tr("Refresh"),
            ButtonVariant::Default,
            true,
            !view.changing,
        ) {
            actions.push(UiAction::Trash(Action::Refresh));
        }
        let folder = selected.filter(|file| is_folder(file) && !view.changing);
        if pill_button(
            ui,
            pal,
            Some(IconKind::Folder),
            tr("Open"),
            ButtonVariant::Primary,
            true,
            folder.is_some(),
        ) {
            actions.extend(folder.map(|file| UiAction::Trash(Action::OpenFolder(file.id.clone()))));
        }
        if writable {
            if pill_button(
                ui,
                pal,
                Some(IconKind::Restore),
                tr("Restore"),
                ButtonVariant::Default,
                true,
                can_restore_selection,
            ) {
                actions.push(UiAction::Trash(Action::RestoreSelected));
            }
            if pill_button(
                ui,
                pal,
                Some(IconKind::Trash),
                tr("Delete Permanently"),
                ButtonVariant::Danger,
                true,
                can_delete_selection,
            ) {
                actions.push(UiAction::Trash(Action::RequestDeleteSelected));
            }
        }
        if view.loading || view.changing {
            ui.spinner();
            ui.label(if view.changing {
                tr("Updating Trash")
            } else {
                tr("Loading Trash")
            });
        }
    });
    ui.separator();
    if let Some(error) = &view.error {
        ui.label(RichText::new(error).color(pal.accent_coral));
    }
    if view.items.is_empty() && !view.loading && view.error.is_none() {
        ui.label(if view.next_page.is_some() {
            tr("Load more to continue browsing Trash.")
        } else {
            tr("No items in Trash here.")
        });
    }
    if view.items.is_empty() && view.next_page.is_none() {
        return;
    }
    let parent = view.crumbs.last().map(|(id, _)| id);
    let select_all_clicked = ScopeList::show(
        ui,
        pal,
        parent,
        (tr("Modified"), 440.0),
        Some(tr("Size")),
        (selected_count, view.items.len(), !view.changing),
        |ui, list| {
            for file in &view.items {
                let modified = file.modified_time.as_deref().and_then(|value| {
                    let (date, time) = value.split_once('T')?;
                    Some(format!("{date} {}", time.get(..5)?))
                });
                let size = file
                    .size
                    .as_deref()
                    .and_then(|size| size.parse().ok())
                    .map(format_bytes);
                let row = ScopeRow {
                    name: &file.name,
                    icon: media_icon(pal, classify_media_kind(&file.name, Some(&file.mime_type))),
                    detail: modified.as_deref().unwrap_or("—"),
                    trailing: size.as_deref().unwrap_or("—"),
                };
                let selected = view.selection.ids.contains(&file.id);
                let (response, checkbox) = list.row(ui, pal, &file.id, row, selected);
                if !view.changing {
                    match row_gesture(&response, selected, checkbox) {
                        Some(RowGesture::Select) => {
                            actions.push(UiAction::Trash(Action::Select(Some(file.id.clone()))))
                        }
                        Some(RowGesture::Toggle) => {
                            actions.push(UiAction::Trash(Action::Toggle(file.id.clone())))
                        }
                        Some(RowGesture::Range(additive)) => actions.push(UiAction::Trash(
                            Action::SelectRange(file.id.clone(), additive),
                        )),
                        Some(RowGesture::Open) if is_folder(file) => {
                            actions.push(UiAction::Trash(Action::OpenFolder(file.id.clone())))
                        }
                        _ => {}
                    }
                    if writable || is_folder(file) {
                        let batch = (selected && selected_count > 1)
                            .then_some((can_restore_selection, can_delete_selection));
                        response.context_menu(|ui| {
                            render_trash_menu(ui, pal, file, writable, batch, actions)
                        });
                    }
                }
            }
            if view.next_page.is_some()
                && pill_button(
                    ui,
                    pal,
                    None,
                    tr("Load More"),
                    ButtonVariant::Default,
                    true,
                    !view.loading && !view.changing,
                )
            {
                actions.push(UiAction::Trash(Action::LoadMore));
            }
            if list.background_clicked(ui) && selected_count != 0 && !view.changing {
                actions.push(UiAction::Trash(Action::Select(None)));
            }
        },
    );
    if select_all_clicked {
        actions.push(UiAction::Trash(if selected_count == view.items.len() {
            Action::Select(None)
        } else {
            Action::SelectAll
        }));
    }
}

//! Confirmation for the exact list of permanently deleted items.

use super::file_ops_modal::modal_cancel_btn;
use super::trash::{TrashAction as Action, TrashDeletion};
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{bento_card, pill_button, BentoLayerAccent, ButtonVariant, IconKind};
use crate::desktop::UiAction;
use eframe::egui;

pub(super) fn render_trash_confirmation(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    item: &TrashDeletion,
    actions: &mut Vec<UiAction>,
) {
    let locale = language(ui.ctx());
    let tr = |text| translate(locale, text);
    let description = if item.files.len() == 1 {
        tr("Permanently delete '{name}' from Google Drive?").replace("{name}", &item.name)
    } else {
        tr("Permanently delete {count} items from Google Drive?")
            .replace("{count}", &item.files.len().to_string())
    };
    bento_card(
        ui,
        pal,
        BentoLayerAccent::Dual,
        tr("Delete Permanently"),
        Some(&description),
        None,
        |ui| {
            ui.label(if item.folder {
            tr("This can also permanently delete the folder's contents. This action cannot be undone.")
        } else {
            tr("This action cannot be undone.")
        });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if pill_button(
                    ui,
                    pal,
                    Some(IconKind::Trash),
                    tr("Permanently Delete"),
                    ButtonVariant::Danger,
                    true,
                    true,
                ) {
                    actions.push(UiAction::Trash(Action::ConfirmDelete));
                }
                modal_cancel_btn(ui, pal, actions);
            });
        },
    );
}

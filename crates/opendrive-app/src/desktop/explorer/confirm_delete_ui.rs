//! Explorer delete confirmation card.

use super::file_ops_modal::modal_cancel_btn;
use crate::design::i18n::tr;
use crate::design::theme::ThemePalette;
use crate::design::widgets::{bento_card, pill_button, BentoLayerAccent, ButtonVariant, IconKind};
use crate::desktop::UiAction;
use eframe::egui;

pub(super) fn render_delete_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    name: &str,
    is_folder: bool,
    count: usize,
    actions: &mut Vec<UiAction>,
) {
    let title = tr(
        ui,
        if count > 1 {
            "Delete Items"
        } else {
            "Delete Item"
        },
    );
    let msg = if count > 1 {
        tr(ui, "Move {count} selected items to Google Drive Trash and delete any local replicas or cached copies?")
            .replace("{count}", &count.to_string())
    } else {
        let kind = tr(ui, if is_folder { "folder" } else { "file" });
        tr(ui, "Move {kind} '{name}' to Google Drive Trash and delete any local replica or cached copy?")
            .replace("{kind}", kind)
            .replace("{name}", name)
    };
    bento_card(
        ui,
        pal,
        BentoLayerAccent::Dual,
        title,
        Some(&msg),
        None,
        |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if pill_button(
                    ui,
                    pal,
                    Some(IconKind::Trash),
                    tr(ui, "Delete"),
                    ButtonVariant::Danger,
                    true,
                    true,
                ) {
                    actions.push(UiAction::ExplorerConfirmDelete);
                }
                modal_cancel_btn(ui, pal, actions);
            });
        },
    );
}

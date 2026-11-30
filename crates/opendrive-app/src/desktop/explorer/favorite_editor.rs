//! Confirmed changes to the current Favorites selection.

use super::favorites::{FavoriteAction as Action, FavoriteEdit, FavoriteEditor};
use super::file_ops_modal::modal_cancel_btn;
use super::ExplorerModal;
use crate::design::i18n::{language, translate};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    bento_card, pill_button, singleline_input, BentoLayerAccent, ButtonVariant, IconKind,
};
use crate::desktop::ControlCenterApp;
use crate::desktop::UiAction;
use eframe::egui::{self, RichText};
use opendrive_store::FavoriteId;
use uuid::Uuid;

impl ControlCenterApp {
    pub(super) fn open_favorite_editor(
        &mut self,
        account: Uuid,
        edit: FavoriteEdit,
        name: String,
        parent: Option<FavoriteId>,
        items: Vec<FavoriteId>,
    ) {
        let excluded = if edit == FavoriteEdit::Move {
            items.as_slice()
        } else {
            &[]
        };
        let destinations = self
            .explorer
            .favorites
            .entry(account)
            .or_default()
            .destinations(excluded);
        self.explorer.modal = Some(ExplorerModal::Favorite(FavoriteEditor {
            account,
            items,
            edit,
            name,
            parent,
            destinations,
            error: None,
        }));
    }

    pub(super) fn save_favorite_edit(&mut self, account: Uuid) {
        let Some(ExplorerModal::Favorite(editor)) = self.explorer.modal.as_mut() else {
            return;
        };
        if editor.account != account {
            return;
        }
        let result = match editor.edit {
            FavoriteEdit::NewFolder => self
                .bridge
                .explorer_create_favorite_folder(account, editor.parent, &editor.name)
                .map(|_| ()),
            FavoriteEdit::AddShortcut(node) => self
                .bridge
                .explorer_add_favorite(account, editor.parent, node, &editor.name)
                .map(|_| ()),
            FavoriteEdit::Rename(id) => {
                self.bridge
                    .explorer_rename_favorite(account, id, &editor.name)
            }
            FavoriteEdit::Move => {
                self.bridge
                    .explorer_move_favorites(account, &editor.items, editor.parent)
            }
            FavoriteEdit::Remove => self
                .bridge
                .explorer_remove_favorites(account, &editor.items),
        };
        match result {
            Ok(()) => {
                self.explorer.modal = None;
                self.refresh_favorites(account);
                self.set_ok("Favorites updated");
            }
            Err(error) => editor.error = Some(error),
        }
    }
}

pub(super) fn render_editor(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    editor: &mut FavoriteEditor,
    actions: &mut Vec<UiAction>,
) {
    let locale = language(ui.ctx());
    let tr = |text| translate(locale, text);
    let (title, button) = match editor.edit {
        FavoriteEdit::NewFolder => (tr("New Favorites Folder"), tr("Create Folder")),
        FavoriteEdit::AddShortcut(_) => (tr("Add to Favorites"), tr("Add Shortcut")),
        FavoriteEdit::Rename(_) => (tr("Rename Favorite"), tr("Save Name")),
        FavoriteEdit::Move if editor.items.len() == 1 => (tr("Move Favorite"), tr("Move")),
        FavoriteEdit::Move => (tr("Move Favorites"), tr("Move")),
        FavoriteEdit::Remove if editor.items.len() == 1 => (tr("Remove Favorite"), tr("Remove")),
        FavoriteEdit::Remove => (tr("Remove Favorites"), tr("Remove")),
    };
    let remove = editor.edit == FavoriteEdit::Remove;
    let move_item = editor.edit == FavoriteEdit::Move;
    let choose_parent = move_item || matches!(editor.edit, FavoriteEdit::AddShortcut(_));
    bento_card(ui, pal, BentoLayerAccent::Dual, title, None, None, |ui| {
        if remove {
            ui.label(if editor.items.len() == 1 {
                tr("Remove '{name}' from Favorites? Any shortcuts inside the folder will also be removed.").replace("{name}", &editor.name)
            } else {
                tr("Remove {count} items from Favorites? Any shortcuts inside selected folders will also be removed.").replace("{count}", &editor.items.len().to_string())
            });
            ui.label(tr("Drive files and folders stay in Drive."));
        } else if !move_item {
            ui.add_sized(
                [ui.available_width(), 34.0],
                singleline_input(&mut editor.name, tr("Name")),
            );
        }
        if choose_parent {
            let selected = editor
                .destinations
                .iter()
                .find_map(|(id, name)| (*id == editor.parent).then_some(name.as_str()))
                .unwrap_or(tr("Favorites"));
            egui::ComboBox::from_id_salt("favorite_destination")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, path) in &editor.destinations {
                        ui.selectable_value(&mut editor.parent, *id, path);
                    }
                });
        }
        if let Some(error) = &editor.error {
            ui.label(RichText::new(error).color(pal.accent_coral));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let variant = if remove {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            };
            let icon = if remove {
                IconKind::Trash
            } else {
                IconKind::Check
            };
            let enabled = remove || move_item || !editor.name.trim().is_empty();
            if pill_button(ui, pal, Some(icon), button, variant, true, enabled) {
                actions.push(UiAction::Favorites(Action::Save));
            }
            modal_cancel_btn(ui, pal, actions);
        });
    });
}

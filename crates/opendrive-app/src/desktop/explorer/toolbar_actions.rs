//! Compact Cloud Explorer action controls: selection chip, Upload/Sync menus, file ops, and clipboard.

use super::file_ops_modal::ExplorerClipboard;
use super::file_ops_ui::{
    mutable_file_op_items, paste_label_for, render_popup_menu_items, PopupMenuItem, FILE_OP_BUTTONS,
};
use super::items::activate_entry_action;
use super::selection::ToolbarSelection;
use crate::design::i18n::{language, tr};
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    menu_dropdown_button, pill_button, pill_button_width, vertical_divider, ButtonVariant, IconKind,
};
use crate::design::widgets_badges::DIVIDER_WIDTH;
use crate::desktop::UiAction;
use eframe::egui::{self, Vec2};
use opendrive_core::{Account, UiLanguage};

const ACTION_GAP: f32 = 6.5;
const OPEN: (IconKind, &str) = (IconKind::External, "Open");
const SYNC: (IconKind, &str) = (IconKind::CloudDownload, "Sync");
const MORE: &str = "More";
const STREAM_URL: (IconKind, &str) = (IconKind::Copy, "Copy Stream URL");
const PASTE_ICON: IconKind = IconKind::Check;
const CLEAR_ICON: IconKind = IconKind::Close;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ActionLayout {
    Inline,
    More,
}

fn row_width(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + widths.len().saturating_sub(1) as f32 * ACTION_GAP
}

fn primary_widths(ui: &egui::Ui, pal: &ThemePalette, selection_width: f32) -> [f32; 4] {
    [
        selection_width,
        DIVIDER_WIDTH,
        pill_button_width(ui, pal, Some(OPEN.0), tr(ui, OPEN.1), true, false),
        pill_button_width(ui, pal, Some(SYNC.0), tr(ui, SYNC.1), true, true),
    ]
}

fn selection_label(ui: &egui::Ui, count: impl std::fmt::Display) -> String {
    if language(ui.ctx()) == UiLanguage::English {
        format!("{count} selected")
    } else {
        format!("{}: {count}", tr(ui, "Selected"))
    }
}

fn widest_selection_width(ui: &egui::Ui, pal: &ThemePalette, capacity: usize) -> f32 {
    // Measure the count label against the current font at the largest possible digit count.
    let digits = capacity.max(1).ilog10() as usize + 1;
    (0..=9)
        .map(|digit| selection_label(ui, digit.to_string().repeat(digits)))
        .map(|label| pill_button_width(ui, pal, Some(CLEAR_ICON), &label, true, false))
        .fold(0.0, f32::max)
}

/// Reserve a width for all selection states in the current folder.
pub(super) fn stable_action_controls_width(
    ui: &egui::Ui,
    pal: &ThemePalette,
    active_acct: Option<&Account>,
    selection_capacity: usize,
    clipboard: Option<&ExplorerClipboard>,
) -> f32 {
    let mut widths = Vec::from(primary_widths(
        ui,
        pal,
        widest_selection_width(ui, pal, selection_capacity),
    ));
    let measure = |icon, label| pill_button_width(ui, pal, Some(icon), tr(ui, label), true, false);
    widths.extend(
        FILE_OP_BUTTONS
            .into_iter()
            .map(|(icon, label)| measure(icon, label)),
    );
    widths.push(measure(STREAM_URL.0, STREAM_URL.1));
    let can_write = active_acct.is_some_and(|a| !a.read_only);
    if let Some(label) = paste_label_for(clipboard, active_acct.map(|a| a.id), can_write) {
        widths.extend([
            DIVIDER_WIDTH,
            measure(PASTE_ICON, label),
            measure(CLEAR_ICON, ""),
        ]);
    }
    row_width(&widths)
}

fn render_inline_item(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    item: PopupMenuItem<'_>,
    label: &str,
    actions: &mut Vec<UiAction>,
) {
    let label = tr(ui, label);
    let icon = Some(item.icon);
    if pill_button(ui, pal, icon, label, item.variant, true, item.enabled) {
        actions.push(item.action);
    }
}

fn render_secondary_actions(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    mut items: Vec<PopupMenuItem<'static>>,
    clipboard: Option<&'static str>,
    layout: ActionLayout,
    actions: &mut Vec<UiAction>,
) {
    let clipboard_items = clipboard.map(|label| {
        [
            PopupMenuItem::new(
                PASTE_ICON,
                label,
                ButtonVariant::TactilePill,
                true,
                UiAction::ExplorerPasteClipboard(None),
            ),
            PopupMenuItem::def(
                CLEAR_ICON,
                "Clear Clipboard",
                UiAction::ExplorerClearClipboard,
            ),
        ]
    });
    if layout == ActionLayout::More {
        items.extend(clipboard_items.into_iter().flatten());
        items.retain(|item| item.enabled);
        let enabled = !items.is_empty();
        let more = tr(ui, MORE);
        let button = menu_dropdown_button(ui, pal, None, more, ButtonVariant::Default, enabled);
        if enabled {
            egui::Popup::menu(&button).show(|ui| render_popup_menu_items(ui, pal, &items, actions));
        }
        return;
    }
    for item in items {
        let label = item.label;
        render_inline_item(ui, pal, item, label, actions);
    }
    if let Some([paste, clear]) = clipboard_items {
        vertical_divider(ui, pal);
        let label = paste.label;
        render_inline_item(ui, pal, paste, label, actions);
        render_inline_item(ui, pal, clear, "", actions);
    }
}

pub(super) fn render_upload_menu(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    enabled: bool,
    actions: &mut Vec<UiAction>,
) {
    let upload = tr(ui, "Upload");
    let icon = Some(IconKind::CloudUpload);
    let button = menu_dropdown_button(ui, pal, icon, upload, ButtonVariant::Default, enabled);
    if enabled {
        egui::Popup::menu(&button).show(|ui| {
            let items = [
                PopupMenuItem::def(
                    IconKind::CloudUpload,
                    "Upload Files",
                    UiAction::ExplorerSyncUpFiles,
                ),
                PopupMenuItem::def(
                    IconKind::Folder,
                    "Upload Folder",
                    UiAction::ExplorerSyncUpFolder,
                ),
            ];
            render_popup_menu_items(ui, pal, &items, actions);
        });
    }
}

fn fits_compact_selection_pill(ui: &egui::Ui, pal: &ThemePalette, label: &str) -> bool {
    let selection_width = pill_button_width(ui, pal, Some(CLEAR_ICON), label, true, false);
    let [selection, divider, open, sync] = primary_widths(ui, pal, selection_width);
    let more = pill_button_width(ui, pal, None, tr(ui, MORE), true, true);
    row_width(&[selection, divider, open, sync, more]) <= ui.available_width()
}

pub(super) fn render_action_controls(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    active_acct: Option<&Account>,
    tsel: &ToolbarSelection,
    clipboard: Option<&ExplorerClipboard>,
    layout: ActionLayout,
    actions: &mut Vec<UiAction>,
) {
    use ButtonVariant as V;
    use IconKind as I;
    use UiAction as A;
    ui.spacing_mut().item_spacing = Vec2::new(ACTION_GAP, 6.0);
    let has_acct = active_acct.is_some();
    let can_write = active_acct.is_some_and(|a| !a.read_only);
    let count = tsel.selected_ids.len();
    let lbl = selection_label(ui, count);
    let show_count =
        count > 0 && (layout == ActionLayout::Inline || fits_compact_selection_pill(ui, pal, &lbl));
    if show_count {
        if pill_button(ui, pal, Some(CLEAR_ICON), &lbl, V::TactilePill, true, true) {
            actions.push(A::ExplorerSelectEntry(None));
        }
        vertical_divider(ui, pal);
    }
    let entry = tsel.single_entry.as_ref();
    let open = tr(ui, OPEN.1);
    if pill_button(
        ui,
        pal,
        Some(OPEN.0),
        open,
        V::Primary,
        true,
        entry.is_some(),
    ) {
        actions.extend(entry.map(activate_entry_action));
    }

    let sync_ok = has_acct && count > 0;
    let sync = tr(ui, SYNC.1);
    let sync_resp = menu_dropdown_button(ui, pal, Some(SYNC.0), sync, V::Default, sync_ok);
    if sync_ok {
        egui::Popup::menu(&sync_resp).show(|ui| {
            let ids = tsel.selected_ids.clone();
            let items = [
                PopupMenuItem::new(
                    I::CloudDownload,
                    "Sync Down",
                    V::Default,
                    true,
                    A::ExplorerSyncDown(ids.clone()),
                ),
                PopupMenuItem::new(
                    I::CloudUpload,
                    "Sync Up",
                    V::Default,
                    can_write,
                    A::ExplorerSyncUpItems(ids.clone()),
                ),
                PopupMenuItem::new(
                    I::CloudClear,
                    "Sync Up & Clear Local",
                    V::Default,
                    can_write,
                    A::ExplorerSyncUpAndClear(ids),
                ),
            ];
            render_popup_menu_items(ui, pal, &items, actions);
        });
    }

    let mutable = can_write && !tsel.mutable_ids.is_empty();
    let mut items: Vec<_> = mutable_file_op_items(&tsel.mutable_ids, mutable && tsel.can_rename)
        .into_iter()
        .map(|(icon, label, variant, action)| {
            PopupMenuItem::new(icon, label, variant, mutable, action)
        })
        .collect();
    if tsel.is_single_video {
        items.push(PopupMenuItem::new(
            STREAM_URL.0,
            STREAM_URL.1,
            V::TactilePill,
            true,
            A::ExplorerCopyStreamUrl(tsel.selected_ids[0]),
        ));
    }
    if layout == ActionLayout::More {
        items.extend(
            entry
                .into_iter()
                .flat_map(super::collaboration::collaboration_items),
        );
        items.extend(entry.and_then(super::favorites::favorite_shortcut_action));
    }
    if count > 0 && !show_count {
        items.insert(
            0,
            PopupMenuItem::def(CLEAR_ICON, "Clear Selection", A::ExplorerSelectEntry(None)),
        );
    }
    let paste = paste_label_for(clipboard, active_acct.map(|a| a.id), can_write);
    render_secondary_actions(ui, pal, items, paste, layout, actions);
}

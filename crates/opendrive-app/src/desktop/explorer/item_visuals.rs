//! Shared Explorer item frames and media icons.

use crate::design::theme::ThemePalette;
use crate::design::widgets::IconKind;
use crate::runtime::explorer_ops::ExplorerEntry;
use eframe::egui::{self, Color32, Frame, Margin, Stroke, Vec2};
use opendrive_core::MediaKind;

pub(super) fn media_icon_and_color(
    pal: &ThemePalette,
    entry: &ExplorerEntry,
) -> (IconKind, Color32) {
    media_icon(pal, entry.media_kind)
}

pub(super) fn media_icon(pal: &ThemePalette, kind: MediaKind) -> (IconKind, Color32) {
    match kind {
        MediaKind::Folder => (IconKind::Folder, pal.accent_blue),
        MediaKind::Image => (IconKind::Image, pal.pop_pink),
        MediaKind::Video => (IconKind::Video, pal.accent_coral),
        MediaKind::Pdf => (IconKind::Pdf, pal.accent_coral),
        MediaKind::Audio => (IconKind::Audio, pal.pop_cyan),
        MediaKind::NativeDoc => (IconKind::DocSheet, pal.ok_fg),
        MediaKind::Archive => (IconKind::Folder, pal.warn_fg),
        MediaKind::CodeText | MediaKind::Other => (IconKind::FileText, pal.text_muted),
    }
}

pub(super) fn item_frame(pal: &ThemePalette, selected: bool, radius: u8, margin: Margin) -> Frame {
    let (fill, stroke) = if selected {
        (pal.accent_blue_tint, Stroke::new(1.5, pal.accent_blue))
    } else {
        (pal.card_alt, Stroke::new(1.5, pal.card_border))
    };
    Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(radius))
        .inner_margin(margin)
}

pub(super) fn paint_entry_icon(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    entry: &ExplorerEntry,
    sz: f32,
) {
    let (icon, col) = media_icon_and_color(pal, entry);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(sz), egui::Sense::hover());
    crate::design::widgets::paint_icon(ui.painter(), rect, icon, col);
}

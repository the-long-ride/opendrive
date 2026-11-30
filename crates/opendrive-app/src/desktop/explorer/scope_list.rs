//! Shared Explorer list rows for Favorites and Trash.

use super::items::{cell_ui, item_style};
use super::list_header::{paint_theme_checkbox, CheckboxState};
use crate::design::i18n::tr;
use crate::design::theme::ThemePalette;
use crate::design::tooltip::attach_smart_tooltip;
use crate::design::widgets::{paint_icon, IconKind};
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

const NAME_X: f32 = 63.0;

pub(super) struct ScopeList {
    width: f32,
    detail: Option<f32>,
    trailing: Option<f32>,
}

pub(super) struct ScopeRow<'a> {
    pub name: &'a str,
    pub icon: (IconKind, Color32),
    pub detail: &'a str,
    pub trailing: &'a str,
}

pub(super) enum RowGesture {
    Select,
    Toggle,
    Range(bool),
    Open,
}

pub(super) fn row_gesture(
    response: &egui::Response,
    selected: bool,
    in_checkbox: bool,
) -> Option<RowGesture> {
    let modifiers = response.ctx.input(|input| input.modifiers);
    let additive = modifiers.command || modifiers.ctrl;
    // A recent click elsewhere can make egui count this pair as a triple click.
    if selected
        && !in_checkbox
        && !additive
        && !modifiers.shift
        && (response.double_clicked() || response.triple_clicked())
    {
        Some(RowGesture::Open)
    } else if response.clicked() {
        Some(if modifiers.shift {
            RowGesture::Range(additive)
        } else if in_checkbox || additive {
            RowGesture::Toggle
        } else {
            RowGesture::Select
        })
    } else if response.secondary_clicked() && !selected {
        Some(RowGesture::Select)
    } else {
        None
    }
}

impl ScopeList {
    pub(super) fn background_clicked(&self, ui: &mut egui::Ui) -> bool {
        let height = ui.clip_rect().bottom() - ui.cursor().top() - 2.0;
        height > 4.0
            && ui
                .allocate_exact_size(Vec2::new(self.width, height), Sense::click())
                .1
                .clicked()
    }

    pub(super) fn show(
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        folder: impl egui::AsIdSalt,
        detail: (&str, f32),
        trailing: Option<&str>,
        selection: (usize, usize, bool),
        contents: impl FnOnce(&mut egui::Ui, &Self),
    ) -> bool {
        let width = (ui.available_width() - 10.0).max(0.0);
        let trailing_width = trailing.filter(|_| width >= 230.0).map(|_| 76.0);
        let list = Self {
            width,
            detail: (width >= detail.1).then_some(if trailing.is_some() { 143.0 } else { 100.0 }),
            trailing: trailing_width,
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 29.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            pal.pill_neutral,
            Stroke::new(1.5, pal.card_border),
            StrokeKind::Inside,
        );
        let (selected, count, enabled) = selection;
        let check = Rect::from_center_size(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            Vec2::splat(16.0),
        );
        let state = if selected == 0 {
            CheckboxState::Unchecked
        } else if selected == count {
            CheckboxState::Checked
        } else {
            CheckboxState::Indeterminate
        };
        let response = ui.interact(
            check.expand(5.0),
            ui.scope_id().with("scope_select_all"),
            if enabled && count != 0 {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hint = tr(
            ui,
            if selected != 0 && selected == count {
                "Clear selection"
            } else {
                "Select all visible items"
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                enabled && count != 0,
                selected != 0 && selected == count,
                hint,
            )
        });
        attach_smart_tooltip(&response, ui, pal, hint);
        paint_theme_checkbox(ui.painter(), check, state, pal, response.hovered());
        list.cells(
            ui,
            pal,
            rect,
            [tr(ui, "Name"), detail.0, trailing.unwrap_or("")],
            true,
        );
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt(folder)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                contents(ui, &list);
            });
        response.clicked()
    }

    fn cells(
        &self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        rect: Rect,
        labels: [&str; 3],
        header: bool,
    ) {
        let right = rect.right() - 12.0;
        let trailing_start = right - self.trailing.unwrap_or_default();
        let detail_end = trailing_start - if self.trailing.is_some() { 16.0 } else { 0.0 };
        let detail_start = detail_end - self.detail.unwrap_or_default();
        let label = |ui: &mut egui::Ui, text: RichText| {
            ui.add(egui::Label::new(text).truncate().selectable(false));
        };
        let name = RichText::new(labels[0])
            .strong()
            .size(if header { 11.5 } else { 13.5 })
            .color(if header {
                pal.text_muted
            } else {
                pal.text_primary
            });
        let metadata = |text: &str| RichText::new(text).size(12.0).color(pal.text_muted);
        cell_ui(
            ui,
            (rect.left() + NAME_X, detail_start - 10.0),
            rect,
            false,
            |ui| {
                label(ui, name);
            },
        );
        if self.detail.is_some() {
            cell_ui(ui, (detail_start, detail_end), rect, false, |ui| {
                label(ui, metadata(labels[1]));
            });
        }
        if self.trailing.is_some() {
            cell_ui(ui, (trailing_start, right), rect, true, |ui| {
                label(ui, metadata(labels[2]));
            });
        }
    }

    pub(super) fn row(
        &self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        id: impl egui::AsIdSalt,
        row: ScopeRow<'_>,
        selected: bool,
    ) -> (egui::Response, bool) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(self.width, 36.0), Sense::hover());
        let response = ui
            .interact(rect, ui.make_persistent_id(id), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let check = Rect::from_center_size(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            Vec2::splat(16.0),
        );
        let in_checkbox = ui.ctx().input(|input| {
            input
                .pointer
                .interact_pos()
                .or(input.pointer.hover_pos())
                .is_some_and(|point| check.expand(5.0).contains(point))
        });
        if ui.is_rect_visible(rect) {
            let (fill, stroke) = item_style(pal, selected, response.hovered());
            ui.painter().rect(
                rect,
                CornerRadius::same(10),
                fill,
                stroke,
                StrokeKind::Inside,
            );
            let state = if selected {
                CheckboxState::Checked
            } else {
                CheckboxState::Unchecked
            };
            paint_theme_checkbox(
                ui.painter(),
                check,
                state,
                pal,
                response.hovered() && in_checkbox,
            );
            let icon = Rect::from_center_size(
                Pos2::new(rect.left() + 47.0, rect.center().y),
                Vec2::splat(18.0),
            );
            paint_icon(ui.painter(), icon, row.icon.0, row.icon.1);
            self.cells(ui, pal, rect, [row.name, row.detail, row.trailing], false);
        }
        (response, in_checkbox)
    }
}

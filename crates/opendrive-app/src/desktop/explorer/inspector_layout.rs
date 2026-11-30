//! Explorer inspector splitters and bounded, independently scrollable sections.

use crate::design::{i18n::tr, theme::ThemePalette};
use eframe::egui::{self, pos2, CursorIcon, Key, Modifiers, Rect, RichText, Sense, UiBuilder};
use std::ops::RangeInclusive;

pub(super) const HANDLE: f32 = 8.0;

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

pub(super) fn splitter(
    ui: &egui::Ui,
    pal: &ThemePalette,
    area: Rect,
    label: &str,
    axis: Axis,
    limits: RangeInclusive<f32>,
    initial: f32,
) -> f32 {
    let id = ui.scope_id().with(label);
    let (extent, cursor, decrease, increase) = match axis {
        Axis::Horizontal => (
            area.width(),
            CursorIcon::ResizeHorizontal,
            Key::ArrowLeft,
            Key::ArrowRight,
        ),
        Axis::Vertical => (
            area.height(),
            CursorIcon::ResizeVertical,
            Key::ArrowUp,
            Key::ArrowDown,
        ),
    };
    let constrain = |value: f32| value.clamp(*limits.start(), *limits.end());
    let fraction = ui.ctx().data(|data| data.get_temp::<f32>(id));
    let position = constrain(fraction.map_or(initial, |fraction| fraction * extent));
    let hit = match axis {
        Axis::Horizontal => Rect::from_min_size(
            pos2(area.left() + position - HANDLE * 0.5, area.top()),
            egui::vec2(HANDLE, area.height()),
        ),
        Axis::Vertical => Rect::from_min_size(
            pos2(area.left(), area.top() + position - HANDLE * 0.5),
            egui::vec2(area.width(), HANDLE),
        ),
    };
    let response = ui
        .interact(hit, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(cursor);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tr(ui, label)));
    if response.clicked() {
        response.request_focus();
    }
    let pointer = response.drag_delta();
    let keyboard = if response.has_focus() {
        ui.input_mut(|input| {
            let decrease = input.consume_key(Modifiers::NONE, decrease);
            let increase = input.consume_key(Modifiers::NONE, increase);
            (i32::from(increase) - i32::from(decrease)) as f32 * 16.0
        })
    } else {
        0.0
    };
    let movement = keyboard
        + match axis {
            Axis::Horizontal => pointer.x,
            Axis::Vertical => pointer.y,
        };
    let next = constrain(position + movement);
    if movement != 0.0 && extent > 0.0 {
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, next / extent));
    }
    let color = if response.hovered() || response.dragged() || response.has_focus() {
        pal.accent_blue
    } else {
        pal.card_border
    };
    let grip = match axis {
        Axis::Horizontal => Rect::from_center_size(
            pos2(area.left() + next, area.center().y),
            egui::vec2(3.0, 34.0_f32.min(area.height())),
        ),
        Axis::Vertical => Rect::from_center_size(
            pos2(area.center().x, area.top() + next),
            egui::vec2(34.0_f32.min(area.width()), 3.0),
        ),
    };
    ui.painter().rect_filled(grip, 2.0, color);
    next
}

pub(super) fn sections(ui: &egui::Ui, pal: &ThemePalette, area: Rect) -> [Rect; 3] {
    let height = area.height();
    let minimum = 70.0_f32.min(height * 0.2);
    let half = (HANDLE * 0.5).min(height * 0.05);
    let second = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(ui.scope_id().with("Recent activity")));
    let second = (height * second.unwrap_or(0.70)).clamp(minimum * 2.0 + half, height - minimum);
    let first = splitter(
        ui,
        pal,
        area,
        "Preview",
        Axis::Vertical,
        minimum..=(second - minimum - half),
        height * 0.36,
    );
    let second = splitter(
        ui,
        pal,
        area,
        "Recent activity",
        Axis::Vertical,
        (first + minimum + half)..=(height - minimum),
        height * 0.70,
    );
    let first = area.top() + first;
    let second = area.top() + second;
    [
        Rect::from_min_max(area.min, pos2(area.right(), first - half)),
        Rect::from_min_max(
            pos2(area.left(), first + half),
            pos2(area.right(), second - half),
        ),
        Rect::from_min_max(pos2(area.left(), second + half), area.max),
    ]
}

pub(super) fn section(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    rect: Rect,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(title).max_rect(rect));
    child.set_clip_rect(child.clip_rect().intersect(rect));
    child.label(RichText::new(tr(ui, title)).strong().color(pal.accent_blue));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(&mut child, body);
}

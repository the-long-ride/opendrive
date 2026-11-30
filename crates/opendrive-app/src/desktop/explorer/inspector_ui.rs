//! Right-hand display for the selection without changing toolbar or row geometry.

use super::inspector::InspectorState;
use super::inspector_layout::{section, sections, splitter, Axis, HANDLE};
use crate::design::formatters::format_bytes;
use crate::design::i18n::tr;
use crate::design::theme::ThemePalette;
use crate::desktop::UiAction;
use crate::runtime::explorer_inspector::{InspectorData, Preview, RecentActivity};
use eframe::egui::{self, Align2, Pos2, Rect, RichText, Sense, UiBuilder};

pub(super) fn render_inspected_browser(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    inspector: &mut InspectorState,
    actions: &mut Vec<UiAction>,
    browser: impl FnOnce(&mut egui::Ui, &mut Vec<UiAction>),
) {
    let available = ui.available_rect_before_wrap();
    ui.allocate_rect(available, Sense::hover());
    let inline = available.width() >= 800.0;
    let boundary = if inline {
        let width = available.width();
        available.left()
            + splitter(
                ui,
                pal,
                available,
                "Explorer Details",
                Axis::Horizontal,
                430.0_f32.max(width * 0.49)..=(width - 224.0),
                width - (width * 0.30).clamp(240.0, 340.0),
            )
    } else {
        available.right() - 27.0
    };
    let browser_rect = Rect::from_min_max(
        available.min,
        Pos2::new(boundary - HANDLE, available.bottom()),
    );
    let inspector_rect = Rect::from_min_max(
        Pos2::new(
            boundary + if inline { HANDLE * 0.5 } else { 0.0 },
            available.top(),
        ),
        available.max,
    );
    let mut browser_child = ui.new_child(
        UiBuilder::new()
            .id_salt("drive_browser")
            .max_rect(browser_rect),
    );
    browser_child.set_clip_rect(browser_child.clip_rect().intersect(browser_rect));
    browser(&mut browser_child, actions);

    let mut details = ui.new_child(
        UiBuilder::new()
            .id_salt("drive_inspector")
            .max_rect(inspector_rect),
    );
    details.set_clip_rect(details.clip_rect().intersect(inspector_rect));
    if inline {
        details
            .painter()
            .rect_filled(inspector_rect, 8.0, pal.card_alt);
        egui::Frame::new().inner_margin(9).show(&mut details, |ui| {
            render_content(ui, pal, inspector, actions);
        });
    } else {
        let (rect, button) = details.allocate_exact_size(egui::vec2(25.0, 23.0), Sense::click());
        let label = tr(
            ui,
            if inspector.narrow_open {
                "Close Explorer Details"
            } else {
                "Open Explorer Details"
            },
        );
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        details.painter().rect_filled(
            rect,
            5.0,
            if button.hovered() {
                pal.pill_neutral
            } else {
                pal.card_alt
            },
        );
        crate::design::widgets::paint_icon(
            details.painter(),
            Rect::from_center_size(rect.center(), egui::Vec2::splat(16.0)),
            crate::design::widgets::IconKind::FileText,
            pal.text_primary,
        );
        if button.on_hover_text(label).clicked() {
            inspector.narrow_open = !inspector.narrow_open;
        }
        let mut open = inspector.narrow_open;
        if open {
            egui::Window::new(tr(ui, "Explorer Details"))
                .id(egui::Id::unique("explorer_details_window"))
                .anchor(Align2::RIGHT_TOP, egui::vec2(-18.0, 44.0))
                .default_size(egui::vec2(266.0, 460.0))
                .min_width(210.0)
                .min_height(200.0)
                .collapsible(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| render_content(ui, pal, inspector, actions));
        }
        inspector.narrow_open = open;
    }
}

fn render_content(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    inspector: &InspectorState,
    actions: &mut Vec<UiAction>,
) {
    ui.label(RichText::new(tr(ui, "Details")).strong());
    if inspector.authorizing {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr(ui, "Authorizing Drive Activity"));
        });
        ui.horizontal_wrapped(|ui| {
            if inspector.auth_link_ready {
                if ui.button(tr(ui, "Open Sign-in")).clicked() {
                    actions.push(UiAction::OpenAuthBrowser);
                }
                if ui.button(tr(ui, "Copy Sign-in Link")).clicked() {
                    actions.push(UiAction::CopyAuthLink);
                }
            }
            if ui.button(tr(ui, "Cancel")).clicked() {
                actions.push(UiAction::CancelAuth);
            }
        });
    }
    let Some(content) = &inspector.content else {
        if inspector.is_loading() {
            ui.spinner();
        } else {
            ui.label(tr(ui, "Select a file or folder."));
        }
        return;
    };
    let data = match content {
        Ok(data) => data,
        Err(error) => {
            ui.label(RichText::new(error).color(pal.accent_coral));
            return;
        }
    };
    let mut area = ui.available_rect_before_wrap();
    let max_height = (ui.ctx().content_rect().height() - 90.0).max(0.0);
    area.set_height(area.height().min(max_height));
    if area.height() < 32.0 || area.width() <= 0.0 {
        return;
    }
    ui.allocate_rect(area, Sense::hover());
    let [preview, metadata, activity] = sections(ui, pal, area);
    section(ui, pal, preview, "Preview", |ui| {
        render_preview(ui, pal, inspector, data, preview.height() - 26.0);
    });
    section(ui, pal, metadata, "Metadata", |ui| {
        render_metadata(ui, pal, data);
    });
    section(ui, pal, activity, "Recent activity", |ui| {
        render_activity(ui, &data.activity, inspector.authorizing, actions);
    });
}

fn render_preview(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    inspector: &InspectorState,
    data: &InspectorData,
    max_height: f32,
) {
    if let Some(texture) = &inspector.texture {
        let size = texture.size_vec2() / ui.ctx().pixels_per_point();
        let scale = (ui.available_width().max(1.0) / size.x)
            .min(max_height.max(1.0) / size.y)
            .min(1.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new(texture).fit_to_exact_size(size * scale));
        });
    } else if matches!(data.preview, Preview::Loading) {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tr(ui, "Loading preview"));
        });
    } else if let Preview::Text(text) = &data.preview {
        ui.add(
            egui::Label::new(RichText::new(text).monospace())
                .wrap()
                .selectable(true),
        );
    } else {
        ui.label(RichText::new(tr(ui, "Preview unavailable")).color(pal.text_muted));
    }
}

fn render_metadata(ui: &mut egui::Ui, pal: &ThemePalette, data: &InspectorData) {
    let file = &data.file;
    let mut field = |label, value: &str| {
        ui.label(RichText::new(tr(ui, label)).small().color(pal.text_muted));
        ui.add(egui::Label::new(value).wrap().selectable(true));
        ui.add_space(4.0);
    };
    field("Name", &file.name);
    field("Type", &file.mime_type);
    if let Some(size) = file
        .size
        .as_deref()
        .and_then(|size| size.parse::<u64>().ok())
    {
        field("Size", &format_bytes(size));
    }
    for (label, value) in [
        ("Modified", file.modified_time.as_deref()),
        ("Created", file.created_time.as_deref()),
        (
            "Owner",
            file.owners
                .first()
                .and_then(|person| person.display_name.as_deref()),
        ),
        ("Description", file.description.as_deref()),
    ] {
        if let Some(value) = value {
            field(label, value);
        }
    }
}

fn render_activity(
    ui: &mut egui::Ui,
    activity: &RecentActivity,
    authorizing: bool,
    actions: &mut Vec<UiAction>,
) {
    match activity {
        RecentActivity::Loading => {
            ui.spinner();
        }
        RecentActivity::ApiDisabled => {
            ui.label(tr(
                ui,
                "Enable the Drive Activity API in your Google Cloud project, then refresh.",
            ));
        }
        RecentActivity::ConsentRequired => {
            ui.label(tr(
                ui,
                "Google authorization is required for the activity feed.",
            ));
            ui.small(tr(
                ui,
                "Enable the Drive Activity API in your Google Cloud project before authorizing.",
            ));
            if ui
                .add_enabled(
                    !authorizing,
                    egui::Button::new(tr(ui, "Authorize Drive Activity")),
                )
                .clicked()
            {
                actions.push(UiAction::AuthorizeExplorerActivity);
            }
        }
        RecentActivity::Unavailable => {
            ui.label(tr(ui, "Drive Activity is unavailable for this item."));
        }
        RecentActivity::Events(events) if events.is_empty() => {
            ui.label(tr(ui, "No recent activity."));
        }
        RecentActivity::Events(events) => {
            for event in events {
                ui.label(RichText::new(tr(ui, event.label())).strong());
                if let Some(target) = &event.target {
                    ui.label(format!("{}: {target}", tr(ui, "Item")));
                }
                if let Some(time) = &event.time {
                    ui.small(time);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "inspector_ui_tests.rs"]
mod tests;

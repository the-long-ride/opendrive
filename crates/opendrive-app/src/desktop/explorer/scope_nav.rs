//! Drive and virtual scope selection with Explorer breadcrumbs.
use super::file_ops_ui::{render_popup_menu_items, PopupMenuItem};
use super::navigation::{Controls, ExplorerNavigation};
use super::ExplorerScope;
use crate::design::i18n::tr;
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    menu_dropdown_button, paint_icon, pill_button, pill_button_tip, ButtonVariant, IconKind,
};
use crate::desktop::UiAction;
use eframe::egui::{self, Align, Event, Key, Layout, PointerButton, Sense, Vec2};
use opendrive_sync::NodeId;

pub(super) fn navigation_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    controls: Controls,
    actions: &mut Vec<UiAction>,
    breadcrumbs: impl FnOnce(&mut egui::Ui, &mut Vec<UiAction>),
) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, 28.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (direction, icon, tip) in [
                (
                    ExplorerNavigation::Up,
                    IconKind::ArrowUp,
                    "Go to parent folder (Alt + Up)",
                ),
                (
                    ExplorerNavigation::Forward,
                    IconKind::ArrowRight,
                    "Go forward (Alt + Right)",
                ),
                (
                    ExplorerNavigation::Back,
                    IconKind::ArrowLeft,
                    "Go back (Alt + Left)",
                ),
            ] {
                if pill_button_tip(
                    ui,
                    pal,
                    Some(icon),
                    "",
                    tip,
                    ButtonVariant::Default,
                    true,
                    controls.enabled(direction),
                ) {
                    actions.push(UiAction::ExplorerNavigate(direction));
                }
            }
            let crumbs_width = ui.available_width().max(0.0);
            ui.allocate_ui_with_layout(
                Vec2::new(crumbs_width, 28.0),
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| {
                    breadcrumbs(ui, actions);
                    ui.set_min_width(crumbs_width);
                },
            );
        },
    );
}

pub(super) fn navigation_shortcut(ctx: &egui::Context, controls: Controls) -> Option<UiAction> {
    ctx.input(|input| {
        input.events.iter().find_map(|event| {
            let direction = match event {
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.alt && !modifiers.ctrl && !modifiers.shift && !modifiers.mac_cmd => {
                    match key {
                        Key::ArrowUp => ExplorerNavigation::Up,
                        Key::ArrowLeft => ExplorerNavigation::Back,
                        Key::ArrowRight => ExplorerNavigation::Forward,
                        _ => return None,
                    }
                }
                Event::PointerButton {
                    button: PointerButton::Extra1,
                    pressed: true,
                    ..
                } => ExplorerNavigation::Back,
                Event::PointerButton {
                    button: PointerButton::Extra2,
                    pressed: true,
                    ..
                } => ExplorerNavigation::Forward,
                _ => return None,
            };
            controls
                .enabled(direction)
                .then_some(UiAction::ExplorerNavigate(direction))
        })
    })
}

fn crumb_label(s: &str, max_c: usize) -> String {
    if s.chars().count() <= max_c {
        s.to_owned()
    } else {
        format!("{}\u{2026}", s.chars().take(max_c).collect::<String>())
    }
}

pub(super) fn render_breadcrumbs(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    scope: ExplorerScope,
    crumbs: &[(NodeId, String)],
    has_acct: bool,
    actions: &mut Vec<UiAction>,
) {
    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
    render_scope_selector(ui, pal, scope, crumbs.len() <= 1, has_acct, actions);
    let last = crumbs.len().saturating_sub(1);
    for (idx, (_, label)) in crumbs.iter().enumerate().skip(1) {
        let (cr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_icon(ui.painter(), cr, IconKind::ChevronRight, pal.text_muted);
        let v = if idx == last {
            ButtonVariant::TactilePill
        } else {
            ButtonVariant::Default
        };
        if pill_button(ui, pal, None, &crumb_label(label, 24), v, true, true) {
            actions.push(UiAction::ExplorerNavigateBreadcrumb(idx));
        }
    }
}

pub(super) fn render_scope_selector(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    scope: ExplorerScope,
    at_root: bool,
    has_account: bool,
    actions: &mut Vec<UiAction>,
) {
    let root_variant = if at_root {
        ButtonVariant::TactilePill
    } else {
        ButtonVariant::Default
    };
    let label = tr(ui, scope.label());
    let response = menu_dropdown_button(ui, pal, None, label, root_variant, has_account);
    if has_account {
        egui::Popup::menu(&response).show(|ui| {
            let items = ExplorerScope::ALL.map(|option| {
                let variant = if option == scope {
                    ButtonVariant::Toggle { selected: true }
                } else {
                    ButtonVariant::Default
                };
                PopupMenuItem::new(
                    option.icon(),
                    option.label(),
                    variant,
                    true,
                    UiAction::ExplorerSwitchScope(option),
                )
            });
            render_popup_menu_items(ui, pal, &items, actions);
        });
    }
}

//! Native owner, version history, and confirmed sharing panel.

use super::collaboration::{CollaborationAction as Action, CollaborationDialog};
use crate::design::i18n::tr;
use crate::design::theme::ThemePalette;
use crate::design::widgets::{
    account_avatar, bento_card, pill_button, BentoLayerAccent, ButtonVariant, IconKind,
};
use crate::desktop::UiAction;
use eframe::egui::{self, RichText};
use opendrive_drive::ShareRole;

fn button(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    icon: IconKind,
    label: &str,
    enabled: bool,
) -> bool {
    pill_button(
        ui,
        palette,
        Some(icon),
        label,
        ButtonVariant::Default,
        true,
        enabled,
    )
}

pub(super) fn render_collaboration(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    dialog: &mut CollaborationDialog,
    actions: &mut Vec<UiAction>,
) {
    let item_name = dialog.name.clone();
    let max_height = (ui.ctx().content_rect().height() - 163.0).max(100.0);
    bento_card(
        ui,
        palette,
        BentoLayerAccent::Dual,
        tr(ui, "Collaboration"),
        Some(&item_name),
        None,
        |ui| {
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .show(ui, |ui| {
                    render_owners(ui, palette, dialog, actions);
                    if !dialog.is_folder {
                        ui.separator();
                        render_versions(ui, palette, dialog, actions);
                    }
                    ui.separator();
                    render_sharing(ui, palette, dialog, actions);
                });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, palette, IconKind::Link, tr(ui, "Copy Drive Link"), true) {
                    actions.push(UiAction::ExplorerCollaboration(Action::CopyLink(
                        dialog.node,
                    )));
                }
                if button(
                    ui,
                    palette,
                    IconKind::Close,
                    tr(ui, "Close"),
                    !dialog.inviting,
                ) {
                    actions.push(UiAction::ExplorerDismissModal);
                }
            });
        },
    );
}

fn render_owners(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    dialog: &CollaborationDialog,
    actions: &mut Vec<UiAction>,
) {
    ui.label(RichText::new(tr(ui, "Owner")).strong());
    match &dialog.details {
        None => {
            ui.spinner();
        }
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(palette.accent_coral));
        }
        Some(Ok(file)) if file.owners.is_empty() => {
            let message = if file.drive_id.is_some() {
                tr(ui, "Owned by a shared drive")
            } else {
                tr(ui, "Owner details unavailable")
            };
            ui.label(message);
        }
        Some(Ok(file)) => {
            for (index, owner) in file.owners.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = owner
                        .display_name
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(tr(ui, "Unknown name"));
                    let initial = name
                        .chars()
                        .next()
                        .unwrap_or('?')
                        .to_uppercase()
                        .to_string();
                    let avatar = dialog
                        .avatars
                        .get(index)
                        .and_then(Option::as_ref)
                        .map(|a| &a.0);
                    account_avatar(ui, palette, avatar, &initial, palette.pop_cyan, 36.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(name).strong());
                        if let Some(email) =
                            owner.email_address.as_deref().filter(|s| !s.is_empty())
                        {
                            ui.label(email);
                            if button(ui, palette, IconKind::Copy, "Copy Email", true) {
                                actions.push(UiAction::ExplorerCollaboration(Action::CopyEmail(
                                    index,
                                )));
                            }
                        } else {
                            ui.label(tr(ui, "Email unavailable"));
                        }
                    });
                });
            }
        }
    }
}

fn render_versions(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    dialog: &CollaborationDialog,
    actions: &mut Vec<UiAction>,
) {
    ui.label(RichText::new(tr(ui, "Version history")).strong());
    if dialog.versions_loaded && dialog.versions.is_empty() {
        ui.label(tr(ui, "Google Drive returned no revisions."));
    }
    for revision in &dialog.versions {
        let when = revision
            .modified_time
            .as_deref()
            .unwrap_or(tr(ui, "Date unavailable"));
        ui.label(
            RichText::new(format!("{} {} · {when}", tr(ui, "Revision"), revision.id)).strong(),
        );
        if let Some(name) = revision
            .last_modifying_user
            .as_ref()
            .and_then(|p| p.display_name.as_deref())
        {
            ui.label(name);
        }
    }
    if let Some(error) = &dialog.versions_error {
        ui.label(RichText::new(error).color(palette.accent_coral));
    }
    if dialog.versions_error.is_some()
        && dialog.next_page.is_some()
        && button(
            ui,
            palette,
            IconKind::Refresh,
            tr(ui, "Restart Version History"),
            true,
        )
    {
        actions.push(UiAction::ExplorerCollaboration(Action::LoadVersions {
            restart: true,
        }));
    }
    if dialog.versions_pending {
        ui.spinner();
    } else if !dialog.versions_loaded || dialog.next_page.is_some() {
        let label = if dialog.versions_loaded {
            tr(ui, "Load More Versions")
        } else {
            tr(ui, "Load Version History")
        };
        if button(ui, palette, IconKind::List, label, true) {
            actions.push(UiAction::ExplorerCollaboration(Action::LoadVersions {
                restart: false,
            }));
        }
    }
}

fn render_sharing(
    ui: &mut egui::Ui,
    palette: &ThemePalette,
    dialog: &mut CollaborationDialog,
    actions: &mut Vec<UiAction>,
) {
    ui.label(RichText::new(tr(ui, "Share with people")).strong());
    if !dialog.writable {
        ui.label(tr(ui, "This account is read-only."));
        return;
    }
    if !dialog.can_share() {
        if dialog.details.is_some() {
            ui.label(tr(ui, "Google Drive does not allow sharing this item."));
        }
        return;
    }
    ui.add_enabled(
        !dialog.inviting,
        egui::TextEdit::multiline(&mut dialog.addresses)
            .desired_rows(2)
            .desired_width(ui.available_width())
            .hint_text(tr(ui, "Email addresses separated by commas or new lines")),
    );
    ui.add_enabled_ui(!dialog.inviting, |ui| {
        egui::ComboBox::from_id_salt("collaboration_role")
            .selected_text(tr(ui, dialog.role.label()))
            .show_ui(ui, |ui| {
                for role in ShareRole::ALL {
                    ui.selectable_value(&mut dialog.role, role, tr(ui, role.label()));
                }
            });
    });
    ui.label(tr(
        ui,
        "Sending invitations grants the selected access and notifies each recipient.",
    ));
    if button(
        ui,
        palette,
        IconKind::Check,
        tr(ui, "Confirm and Send"),
        !dialog.inviting && !dialog.addresses.trim().is_empty(),
    ) {
        actions.push(UiAction::ExplorerCollaboration(Action::ConfirmInvites));
    }
    if dialog.inviting {
        ui.spinner();
    }
    match &dialog.invitations {
        Some(Ok(results)) => {
            for invite in results {
                if let Some(error) = &invite.error {
                    ui.label(
                        RichText::new(format!("{} · {error}", invite.email))
                            .color(palette.accent_coral),
                    );
                } else {
                    ui.label(format!("{} · {}", invite.email, tr(ui, "Invitation sent")));
                }
            }
        }
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(palette.accent_coral));
        }
        None => {}
    }
}

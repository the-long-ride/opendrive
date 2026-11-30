//! Applies collaboration results to their originating Explorer interaction.

use super::collaboration::{Avatar, CollaborationResult};
use crate::desktop::ControlCenterApp;
use eframe::egui;
use uuid::Uuid;

impl ControlCenterApp {
    pub(crate) fn finish_collaboration(&mut self, account_id: Uuid, result: CollaborationResult) {
        if !self.explorer.open || self.explorer.active_account_id != Some(account_id) {
            return;
        }
        let ctx = self.repaint_ctx.clone();
        match result {
            CollaborationResult::Link(id, result) => {
                if self.explorer.collaboration_link_request == Some(id) {
                    self.explorer.collaboration_link_request = None;
                    match result {
                        Ok(link) => {
                            self.pending_clipboard = Some(link);
                            self.set_ok("Copied Google Drive link");
                        }
                        Err(error) => self.set_err(error),
                    }
                }
            }
            CollaborationResult::Details {
                request_id,
                details,
                avatars,
            } => {
                if let Some(dialog) = self
                    .collaboration_dialog()
                    .filter(|d| d.request_id == request_id)
                {
                    dialog.details = Some(*details);
                    if let Some(ctx) = ctx {
                        dialog.avatars = avatars
                            .into_iter()
                            .enumerate()
                            .map(|(index, image)| {
                                image.map(|image| {
                                    Avatar(ctx.load_texture(
                                        format!("drive-owner-{request_id}-{index}"),
                                        image,
                                        egui::TextureOptions::LINEAR,
                                    ))
                                })
                            })
                            .collect();
                    }
                }
            }
            CollaborationResult::Versions(id, result) => {
                if let Some(dialog) = self.collaboration_dialog().filter(|d| d.request_id == id) {
                    dialog.versions_pending = false;
                    match result {
                        Ok(page) => {
                            dialog.next_page = page.next_page_token;
                            dialog.versions.extend(page.revisions);
                            dialog.versions_loaded = true;
                        }
                        Err(error) => dialog.versions_error = Some(error),
                    }
                }
            }
            CollaborationResult::Invitations(id, result) => {
                if let Some(dialog) = self.collaboration_dialog().filter(|d| d.request_id == id) {
                    dialog.inviting = false;
                    if let Ok(results) = &result {
                        dialog.addresses = results
                            .iter()
                            .filter(|result| result.error.is_some())
                            .map(|result| result.email.as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                    }
                    dialog.invitations = Some(result);
                }
            }
        }
    }
}

//! Explorer collaboration dialog state and account-scoped actions.

use super::file_ops_ui::{is_mutable_entry, PopupMenuItem};
use super::jobs::ExplorerJobEvent;
use super::ExplorerModal;
use crate::design::widgets::IconKind;
use crate::desktop::{ControlCenterApp, UiAction};
use crate::runtime::explorer_collaboration::{InviteRecipients, InviteResult};
use crate::runtime::explorer_ops::ExplorerEntry;
use eframe::egui;
use opendrive_drive::{DriveFileDetails, Revision, RevisionPage, ShareRole};
use opendrive_sync::NodeId;
use uuid::Uuid;

const COLLABORATION_BUTTONS: [(IconKind, &str); 2] = [
    (IconKind::FileText, "Collaboration"),
    (IconKind::Link, "Copy Drive Link"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollaborationAction {
    Open(NodeId),
    CopyLink(NodeId),
    CopyEmail(usize),
    LoadVersions { restart: bool },
    ConfirmInvites,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Avatar(pub egui::TextureHandle);

impl std::fmt::Debug for Avatar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.id().fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollaborationDialog {
    pub(super) request_id: Uuid,
    pub(super) node: NodeId,
    pub(super) is_folder: bool,
    pub(super) name: String,
    pub(super) writable: bool,
    pub(super) details: Option<Result<DriveFileDetails, String>>,
    pub(super) avatars: Vec<Option<Avatar>>,
    pub(super) versions: Vec<Revision>,
    pub(super) next_page: Option<String>,
    pub(super) versions_loaded: bool,
    pub(super) versions_pending: bool,
    pub(super) versions_error: Option<String>,
    pub(super) addresses: String,
    pub(super) role: ShareRole,
    pub(super) inviting: bool,
    pub(super) invitations: Option<Result<Vec<InviteResult>, String>>,
}

impl CollaborationDialog {
    fn new(entry: &ExplorerEntry, writable: bool) -> Self {
        Self {
            request_id: Uuid::new_v4(),
            node: entry.id,
            is_folder: entry.is_folder,
            name: entry.name.clone(),
            writable,
            details: None,
            avatars: Vec::new(),
            versions: Vec::new(),
            next_page: None,
            versions_loaded: false,
            versions_pending: false,
            versions_error: None,
            addresses: String::new(),
            role: ShareRole::default(),
            inviting: false,
            invitations: None,
        }
    }

    pub(super) fn can_share(&self) -> bool {
        self.writable
            && self.details.as_ref().is_some_and(|details| {
                matches!(details, Ok(file) if file.capabilities.can_share && !file.trashed)
            })
    }
}

pub(crate) enum CollaborationResult {
    Details {
        request_id: Uuid,
        details: Box<Result<DriveFileDetails, String>>,
        avatars: Vec<Option<egui::ColorImage>>,
    },
    Versions(Uuid, Result<RevisionPage, String>),
    Invitations(Uuid, Result<Vec<InviteResult>, String>),
    Link(Uuid, Result<String, String>),
}

pub(super) fn collaboration_items(entry: &ExplorerEntry) -> Vec<PopupMenuItem<'static>> {
    if entry.drive_id.is_empty() || !is_mutable_entry(entry) {
        return Vec::new();
    }
    let [(info, collaboration), (link, copy)] = COLLABORATION_BUTTONS;
    vec![
        PopupMenuItem::def(
            info,
            collaboration,
            UiAction::ExplorerCollaboration(CollaborationAction::Open(entry.id)),
        ),
        PopupMenuItem::def(
            link,
            copy,
            UiAction::ExplorerCollaboration(CollaborationAction::CopyLink(entry.id)),
        ),
    ]
}

impl super::ExplorerState {
    pub(crate) fn cancel_collaboration_link_copy(&mut self) {
        self.collaboration_link_request = None;
    }
}

impl ControlCenterApp {
    pub(super) fn collaboration_dialog(&mut self) -> Option<&mut CollaborationDialog> {
        match self.explorer.modal.as_mut()? {
            ExplorerModal::Collaboration(dialog) => Some(dialog),
            _ => None,
        }
    }

    pub(crate) fn collaboration_inviting(&self) -> bool {
        matches!(&self.explorer.modal, Some(ExplorerModal::Collaboration(dialog)) if dialog.inviting)
    }

    fn spawn_collaboration_job(
        &mut self,
        account_id: Uuid,
        work: impl FnOnce(crate::runtime::bridge::Bridge) -> CollaborationResult + Send + 'static,
    ) {
        self.spawn_explorer_job(account_id, move |bridge| {
            Ok(ExplorerJobEvent::Collaboration {
                account_id,
                result: work(bridge),
            })
        });
    }

    pub(crate) fn handle_collaboration(&mut self, action: CollaborationAction) {
        let Some(account_id) = self.explorer.active_account_id else {
            return;
        };
        match action {
            CollaborationAction::Open(node) => {
                if self.collaboration_inviting() {
                    return;
                }
                let Some(entry) = self
                    .explorer
                    .active_session()
                    .and_then(|session| session.entries.iter().find(|entry| entry.id == node))
                    .filter(|entry| !entry.drive_id.is_empty() && is_mutable_entry(entry))
                else {
                    return;
                };
                let writable = self
                    .state
                    .accounts
                    .iter()
                    .any(|a| a.id == account_id && !a.read_only);
                let dialog = CollaborationDialog::new(entry, writable);
                let request_id = dialog.request_id;
                self.explorer.modal = Some(ExplorerModal::Collaboration(Box::new(dialog)));
                self.spawn_collaboration_job(account_id, move |bridge| {
                    let details = bridge.explorer_file_details(account_id, node);
                    let avatars = details
                        .as_ref()
                        .ok()
                        .map(|file| {
                            bridge
                                .collaboration_owner_avatars(file)
                                .into_iter()
                                .map(|bytes| {
                                    bytes
                                        .as_deref()
                                        .and_then(crate::design::avatars::decode_avatar_color_image)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    CollaborationResult::Details {
                        request_id,
                        details: Box::new(details),
                        avatars,
                    }
                });
            }
            CollaborationAction::CopyLink(node) => {
                let request_id = Uuid::new_v4();
                self.explorer.collaboration_link_request = Some(request_id);
                if let Some(link) = self
                    .collaboration_dialog()
                    .filter(|dialog| dialog.node == node)
                    .and_then(|dialog| dialog.details.as_ref()?.as_ref().ok()?.drive_link())
                {
                    self.finish_collaboration(
                        account_id,
                        CollaborationResult::Link(request_id, Ok(link)),
                    );
                    return;
                }
                self.spawn_collaboration_job(account_id, move |bridge| {
                    CollaborationResult::Link(
                        request_id,
                        bridge
                            .explorer_file_details(account_id, node)
                            .and_then(|file| {
                                file.drive_link()
                                    .ok_or_else(|| "Drive link unavailable".into())
                            }),
                    )
                });
            }
            CollaborationAction::CopyEmail(index) => {
                if let Some(email) = self
                    .collaboration_dialog()
                    .and_then(|dialog| {
                        dialog
                            .details
                            .as_ref()?
                            .as_ref()
                            .ok()?
                            .owners
                            .get(index)?
                            .email_address
                            .clone()
                    })
                    .filter(|email| !email.is_empty())
                {
                    self.explorer.collaboration_link_request = None;
                    self.pending_clipboard = Some(email);
                    self.set_ok("Copied owner email");
                }
            }
            CollaborationAction::LoadVersions { restart } => {
                let Some(dialog) = self.collaboration_dialog().filter(|dialog| {
                    !dialog.is_folder
                        && !dialog.versions_pending
                        && (restart || !dialog.versions_loaded || dialog.next_page.is_some())
                }) else {
                    return;
                };
                if restart {
                    dialog.next_page = None;
                    dialog.versions.clear();
                    dialog.versions_loaded = false;
                }
                dialog.versions_pending = true;
                dialog.versions_error = None;
                let (request_id, node, page) =
                    (dialog.request_id, dialog.node, dialog.next_page.clone());
                self.spawn_collaboration_job(account_id, move |bridge| {
                    CollaborationResult::Versions(
                        request_id,
                        bridge.explorer_revisions(account_id, node, page.as_deref()),
                    )
                });
            }
            CollaborationAction::ConfirmInvites => {
                let Some(dialog) = self
                    .collaboration_dialog()
                    .filter(|dialog| dialog.can_share() && !dialog.inviting)
                else {
                    return;
                };
                let recipients = match InviteRecipients::parse(&dialog.addresses) {
                    Ok(recipients) => recipients,
                    Err(error) => {
                        dialog.invitations = Some(Err(error));
                        return;
                    }
                };
                dialog.inviting = true;
                dialog.invitations = None;
                let (request_id, node, role) = (dialog.request_id, dialog.node, dialog.role);
                self.spawn_collaboration_job(account_id, move |bridge| {
                    CollaborationResult::Invitations(
                        request_id,
                        bridge.explorer_invite(account_id, node, &recipients, role),
                    )
                });
            }
        }
    }
}

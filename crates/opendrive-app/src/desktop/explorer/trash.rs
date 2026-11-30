//! Trash navigation, paginated loading, and explicit permanent deletion.

use super::jobs::ExplorerJobEvent;
use super::scope_selection::ScopeSelection;
use super::{ExplorerModal, ExplorerScope};
use crate::desktop::ControlCenterApp;
use crate::runtime::explorer_trash::TrashMutation;
use opendrive_drive::{DriveFileDetails, TrashPage};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrashAction {
    Navigate(usize),
    OpenFolder(String),
    Select(Option<String>),
    Toggle(String),
    SelectRange(String, bool),
    SelectAll,
    Refresh,
    LoadMore,
    Restore(String),
    RestoreSelected,
    RequestDelete(String),
    RequestDeleteSelected,
    ConfirmDelete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashDeletion {
    account: Uuid,
    pub(super) files: Vec<String>,
    pub(super) name: String,
    pub(super) folder: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct TrashView {
    pub(super) crumbs: Vec<(String, String)>,
    pub(super) items: Vec<DriveFileDetails>,
    pub(super) selection: ScopeSelection<String>,
    pub(super) next_page: Option<String>,
    pub(super) loading: bool,
    pub(super) changing: bool,
    pub(super) error: Option<String>,
    revision: u64,
}

pub(super) fn is_folder(file: &DriveFileDetails) -> bool {
    file.mime_type == "application/vnd.google-apps.folder"
}

pub(super) fn can_restore(file: &DriveFileDetails) -> bool {
    file.explicitly_trashed && file.capabilities.can_untrash
}

impl TrashView {
    fn visible_ids(&self) -> Vec<String> {
        self.items.iter().map(|file| file.id.clone()).collect()
    }

    pub(super) fn selected_files(&self) -> impl Iterator<Item = &DriveFileDetails> {
        self.items
            .iter()
            .filter(|file| self.selection.ids.contains(&file.id))
    }
}

impl ControlCenterApp {
    pub(super) fn in_trash(&self, account: Uuid) -> bool {
        self.explorer
            .sessions
            .get(&account)
            .is_some_and(|s| s.scope == ExplorerScope::Trash)
    }

    pub(crate) fn handle_trash(&mut self, action: TrashAction) {
        let Some(account) = self
            .explorer
            .active_account_id
            .filter(|id| self.explorer.open && self.in_trash(*id))
        else {
            return;
        };
        if self.collaboration_inviting() {
            return;
        }
        let view = self.explorer.trash.entry(account).or_default();
        if view.changing {
            return;
        }
        let lookup = |id: &str| view.items.iter().find(|file| file.id == id);
        match action {
            TrashAction::Select(id) => {
                view.selection.select(id.filter(|id| lookup(id).is_some()));
            }
            TrashAction::Toggle(id) if lookup(&id).is_some() => view.selection.toggle(id),
            TrashAction::SelectRange(id, additive) => {
                let visible = view.visible_ids();
                view.selection.range(&id, &visible, additive);
            }
            TrashAction::SelectAll => {
                let visible = view.visible_ids();
                view.selection.all(visible);
            }
            TrashAction::Navigate(depth) => {
                if depth < view.crumbs.len() {
                    view.crumbs.truncate(depth);
                    view.selection.select(None);
                    view.items.clear();
                    self.refresh_trash(account, false);
                }
            }
            TrashAction::OpenFolder(id) => {
                if let Some(file) = lookup(&id).filter(|file| is_folder(file)) {
                    view.crumbs.push((id, file.name.clone()));
                    view.selection.select(None);
                    view.items.clear();
                    self.refresh_trash(account, false);
                }
            }
            TrashAction::Refresh => self.refresh_trash(account, false),
            TrashAction::LoadMore if !view.loading => self.refresh_trash(account, true),
            TrashAction::Restore(id) => {
                if lookup(&id).is_some_and(can_restore) {
                    self.spawn_trash_mutation(account, vec![id], TrashMutation::Restore);
                }
            }
            TrashAction::RestoreSelected => {
                if !view.selection.ids.is_empty() && view.selected_files().all(can_restore) {
                    let files = view.selection.ids.clone();
                    self.spawn_trash_mutation(account, files, TrashMutation::Restore);
                }
            }
            TrashAction::RequestDelete(_) | TrashAction::RequestDeleteSelected => {
                let selected = match action {
                    TrashAction::RequestDelete(id) => lookup(&id).into_iter().collect::<Vec<_>>(),
                    _ => view.selected_files().collect(),
                };
                if let Some(first) = selected
                    .first()
                    .filter(|_| selected.iter().all(|file| file.capabilities.can_delete))
                {
                    self.explorer.modal = Some(ExplorerModal::TrashDelete(TrashDeletion {
                        account,
                        files: selected.iter().map(|file| file.id.clone()).collect(),
                        name: first.name.clone(),
                        folder: selected.iter().any(|file| is_folder(file)),
                    }));
                }
            }
            TrashAction::ConfirmDelete => {
                if matches!(&self.explorer.modal, Some(ExplorerModal::TrashDelete(item)) if item.account == account)
                {
                    if let Some(ExplorerModal::TrashDelete(item)) = self.explorer.modal.take() {
                        self.spawn_trash_mutation(
                            account,
                            item.files,
                            TrashMutation::DeletePermanently,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn refresh_trash(&mut self, account: Uuid, append: bool) {
        let view = self.explorer.trash.entry(account).or_default();
        let page = if append {
            let Some(next) = view.next_page.clone() else {
                return;
            };
            Some(next)
        } else {
            view.next_page = None;
            None
        };
        view.revision = view.revision.wrapping_add(1);
        view.loading = true;
        view.error = None;
        let revision = view.revision;
        let parent = view.crumbs.last().map(|(id, _)| id.clone());
        self.spawn_explorer_job(account, move |bridge| {
            let result = bridge.explorer_trash(account, parent.as_deref(), page.as_deref());
            Ok(ExplorerJobEvent::TrashListed {
                account,
                revision,
                append,
                result,
            })
        });
    }

    pub(crate) fn finish_trash_list(
        &mut self,
        account: Uuid,
        revision: u64,
        append: bool,
        result: Result<TrashPage, String>,
    ) {
        let Some(view) = self
            .explorer
            .trash
            .get_mut(&account)
            .filter(|view| view.revision == revision)
        else {
            return;
        };
        view.loading = false;
        match result {
            Ok(page) => {
                if !append {
                    view.items.clear();
                }
                view.next_page = page.next_page_token;
                for item in page.files {
                    if !view.items.iter().any(|other| other.id == item.id) {
                        view.items.push(item);
                    }
                }
                let visible = view.visible_ids();
                view.selection.retain(&visible);
                view.error = None;
            }
            Err(error) => {
                view.error = Some(error);
                if append {
                    view.next_page = None;
                    self.refresh_trash(account, false);
                }
            }
        }
    }
}

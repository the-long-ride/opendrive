//! Account-local Explorer shortcuts and virtual folder commands.

use super::file_ops_ui::{is_mutable_entry, PopupMenuItem};
use super::jobs::ExplorerJobEvent;
use super::ExplorerScope;
use crate::design::widgets::IconKind;
use crate::desktop::{ControlCenterApp, UiAction};
use crate::runtime::explorer_ops::ExplorerEntry;
use opendrive_store::{Favorite, FavoriteId};
use opendrive_sync::NodeId;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FavoriteAction {
    AddShortcut(NodeId),
    NewFolder,
    Open(FavoriteId),
    Select(Option<FavoriteId>),
    Toggle(FavoriteId),
    SelectRange(FavoriteId, bool),
    SelectAll,
    Navigate(Option<FavoriteId>),
    Rename(FavoriteId),
    Move(FavoriteId),
    MoveSelected,
    Remove(FavoriteId),
    RemoveSelected,
    Save,
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FavoriteEdit {
    NewFolder,
    AddShortcut(NodeId),
    Rename(FavoriteId),
    Move,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteEditor {
    pub(super) account: Uuid,
    pub(super) items: Vec<FavoriteId>,
    pub(super) edit: FavoriteEdit,
    pub(super) name: String,
    pub(super) parent: Option<FavoriteId>,
    pub(super) destinations: Vec<(Option<FavoriteId>, String)>,
    pub(super) error: Option<String>,
}

pub(super) fn favorite_shortcut_action(entry: &ExplorerEntry) -> Option<PopupMenuItem<'static>> {
    (!entry.drive_id.is_empty() && is_mutable_entry(entry)).then(|| {
        PopupMenuItem::def(
            IconKind::Star,
            "Add to Favorites",
            UiAction::Favorites(FavoriteAction::AddShortcut(entry.id)),
        )
    })
}

impl ControlCenterApp {
    pub(super) fn refresh_favorites(&mut self, account: Uuid) {
        let view = self.explorer.favorites.entry(account).or_default();
        match self.bridge.explorer_favorites(account) {
            Ok(items) => {
                if view
                    .folder
                    .is_some_and(|id| !items.iter().any(|item| item.id == id))
                {
                    view.folder = None;
                }
                view.items = items;
                let visible = view.visible_ids();
                view.selection.retain(&visible);
                view.error = None;
            }
            Err(error) => view.error = Some(error),
        }
    }

    pub(crate) fn handle_favorite(&mut self, action: FavoriteAction) {
        let Some(account) = self
            .explorer
            .active_account_id
            .filter(|_| self.explorer.open)
        else {
            return;
        };
        if self.collaboration_inviting() {
            return;
        }
        let in_favorites = self
            .explorer
            .active_session()
            .is_some_and(|s| s.scope == ExplorerScope::Favorites);
        match action {
            FavoriteAction::AddShortcut(node) if !in_favorites => {
                let Some(name) = self
                    .explorer
                    .active_session()
                    .and_then(|s| s.entries.iter().find(|entry| entry.id == node))
                    .map(|entry| entry.name.clone())
                else {
                    return;
                };
                self.refresh_favorites(account);
                self.open_favorite_editor(
                    account,
                    FavoriteEdit::AddShortcut(node),
                    name,
                    None,
                    Vec::new(),
                );
            }
            FavoriteAction::Save => self.save_favorite_edit(account),
            action if in_favorites => self.handle_favorite_scope(account, action),
            _ => {}
        }
    }

    fn handle_favorite_scope(&mut self, account: Uuid, action: FavoriteAction) {
        let view = self.explorer.favorites.entry(account).or_default();
        let lookup = |id| view.items.iter().find(|item| item.id == id);
        match action {
            FavoriteAction::Select(id) => {
                let id = id.filter(|id| view.visible_items().any(|item| item.id == *id));
                view.selection.select(id);
            }
            FavoriteAction::Toggle(id) if view.visible_items().any(|item| item.id == id) => {
                view.selection.toggle(id)
            }
            FavoriteAction::SelectRange(id, additive) => {
                let visible = view.visible_ids();
                view.selection.range(&id, &visible, additive);
            }
            FavoriteAction::SelectAll => {
                let visible = view.visible_ids();
                view.selection.all(visible);
            }
            FavoriteAction::Navigate(folder) => {
                if folder.is_none_or(|id| lookup(id).is_some_and(Favorite::is_folder)) {
                    view.folder = folder;
                    view.selection.select(None);
                    self.explorer.favorite_open_request = None;
                }
            }
            FavoriteAction::Open(id) => {
                let Some(item) = lookup(id) else { return };
                if item.is_folder() {
                    view.folder = Some(id);
                    view.selection.select(None);
                    self.explorer.favorite_open_request = None;
                } else {
                    let request = Uuid::new_v4();
                    self.explorer.favorite_open_request = Some(request);
                    self.spawn_explorer_job(account, move |bridge| {
                        Ok(ExplorerJobEvent::FavoriteResolved {
                            account_id: account,
                            request,
                            result: bridge.explorer_resolve_favorite(account, id),
                        })
                    });
                }
            }
            FavoriteAction::Refresh => self.refresh_favorites(account),
            FavoriteAction::NewFolder => {
                let parent = view.folder;
                self.open_favorite_editor(
                    account,
                    FavoriteEdit::NewFolder,
                    String::new(),
                    parent,
                    Vec::new(),
                );
            }
            FavoriteAction::Rename(id) | FavoriteAction::Move(id) | FavoriteAction::Remove(id) => {
                if let Some(item) = lookup(id) {
                    let edit = match action {
                        FavoriteAction::Rename(_) => FavoriteEdit::Rename(id),
                        FavoriteAction::Move(_) => FavoriteEdit::Move,
                        _ => FavoriteEdit::Remove,
                    };
                    let (name, parent) = (item.name.clone(), item.parent_id);
                    self.open_favorite_editor(account, edit, name, parent, vec![id]);
                }
            }
            FavoriteAction::MoveSelected | FavoriteAction::RemoveSelected => {
                let Some(first) = view.selection.ids.first().and_then(|id| lookup(*id)) else {
                    return;
                };
                let edit = if action == FavoriteAction::MoveSelected {
                    FavoriteEdit::Move
                } else {
                    FavoriteEdit::Remove
                };
                let items = view.selection.ids.clone();
                let (name, parent) = (first.name.clone(), view.folder);
                self.open_favorite_editor(account, edit, name, parent, items);
            }
            _ => {}
        }
    }

    pub(crate) fn finish_favorite_open(
        &mut self,
        account: Uuid,
        request: Uuid,
        result: Result<ExplorerEntry, String>,
    ) {
        if self.explorer.favorite_open_request != Some(request)
            || !self.explorer.open
            || self.explorer.active_account_id != Some(account)
            || self
                .explorer
                .active_session()
                .is_none_or(|s| s.scope != ExplorerScope::Favorites)
        {
            return;
        }
        self.explorer.favorite_open_request = None;
        match result {
            Ok(entry) if entry.is_folder => {
                match self.bridge.explorer_favorite_breadcrumbs(account, entry.id) {
                    Ok(path) => {
                        let previous = self.explorer.navigation_location();
                        let session = self.explorer.sessions.entry(account).or_default();
                        session.scope = if path
                            .first()
                            .is_some_and(|(_, name)| name == "Shared with me")
                        {
                            ExplorerScope::SharedWithMe
                        } else {
                            ExplorerScope::MyDrive
                        };
                        session.breadcrumbs = path;
                        session.search_query.clear();
                        session.clear_selection();
                        self.navigate_explorer_folder(account, entry.id);
                        self.explorer.record_visit(previous);
                    }
                    Err(error) => self.set_err(error),
                }
            }
            Ok(entry) => self.spawn_explorer_open(account, entry.id),
            Err(error) => self.set_err(error),
        }
    }
}

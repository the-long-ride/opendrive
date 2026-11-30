//! Account-scoped folder history and Explorer navigation commands.

use super::{favorites::FavoriteAction, trash::TrashAction, ExplorerScope, ExplorerState};
use crate::desktop::{ControlCenterApp, UiAction};
use opendrive_store::FavoriteId;
use opendrive_sync::NodeId;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerNavigation {
    Up,
    Back,
    Forward,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Location {
    Drive(ExplorerScope, Vec<(NodeId, String)>),
    Favorites(Option<FavoriteId>),
    Trash(Vec<(String, String)>),
}

#[derive(Debug, Clone, Default)]
pub(super) struct History {
    back: Vec<Location>,
    forward: Vec<Location>,
}

impl History {
    fn visit(&mut self, previous: Location) {
        if self.back.len() == 64 {
            self.back.remove(0);
        }
        self.back.push(previous);
        self.forward.clear();
    }

    fn step(&mut self, current: Location, direction: ExplorerNavigation) -> Option<Location> {
        let (from, to) = match direction {
            ExplorerNavigation::Back => (&mut self.back, &mut self.forward),
            ExplorerNavigation::Forward => (&mut self.forward, &mut self.back),
            ExplorerNavigation::Up => return None,
        };
        let next = from.pop()?;
        to.push(current);
        Some(next)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Controls {
    pub(super) up: bool,
    pub(super) back: bool,
    pub(super) forward: bool,
}

impl Controls {
    pub(super) fn enabled(self, direction: ExplorerNavigation) -> bool {
        match direction {
            ExplorerNavigation::Up => self.up,
            ExplorerNavigation::Back => self.back,
            ExplorerNavigation::Forward => self.forward,
        }
    }
}

pub(crate) fn records_visit(action: &UiAction) -> bool {
    matches!(
        action,
        UiAction::ExplorerSwitchScope(_)
            | UiAction::ExplorerNavigateNode(_)
            | UiAction::ExplorerNavigateBreadcrumb(_)
            | UiAction::ExplorerOpenItem(_)
            | UiAction::Favorites(FavoriteAction::Open(_) | FavoriteAction::Navigate(_))
            | UiAction::Trash(TrashAction::OpenFolder(_) | TrashAction::Navigate(_))
    )
}

impl ExplorerState {
    pub(crate) fn navigation_location(&self) -> Option<(Uuid, Location)> {
        let account = self.active_account_id.filter(|_| self.open)?;
        let session = self.sessions.get(&account)?;
        let location = match session.scope {
            ExplorerScope::Favorites => {
                Location::Favorites(self.favorites.get(&account).and_then(|view| view.folder))
            }
            ExplorerScope::Trash => Location::Trash(
                self.trash
                    .get(&account)
                    .map_or_else(Vec::new, |view| view.crumbs.clone()),
            ),
            scope if !session.breadcrumbs.is_empty() => {
                Location::Drive(scope, session.breadcrumbs.clone())
            }
            _ => return None,
        };
        Some((account, location))
    }

    pub(crate) fn record_visit(&mut self, previous: Option<(Uuid, Location)>) {
        let Some((account, location)) = previous else {
            return;
        };
        if self
            .navigation_location()
            .is_some_and(|(active, current)| active == account && current != location)
        {
            self.navigation.entry(account).or_default().visit(location);
            self.last_item_click = None;
        }
    }

    fn parent_action(&self) -> Option<UiAction> {
        let account = self.active_account_id?;
        let session = self.sessions.get(&account)?;
        match session.scope {
            ExplorerScope::Favorites => {
                let view = self.favorites.get(&account)?;
                let id = view.folder?;
                let folder = view.items.iter().find(|folder| folder.id == id)?;
                Some(UiAction::Favorites(FavoriteAction::Navigate(
                    folder.parent_id,
                )))
            }
            ExplorerScope::Trash => {
                let depth = self.trash.get(&account)?.crumbs.len().checked_sub(1)?;
                Some(UiAction::Trash(TrashAction::Navigate(depth)))
            }
            _ => Some(UiAction::ExplorerNavigateBreadcrumb(
                session.breadcrumbs.len().checked_sub(2)?,
            )),
        }
    }

    pub(super) fn navigation_controls(&self) -> Controls {
        let history = self
            .active_account_id
            .and_then(|id| self.navigation.get(&id));
        Controls {
            up: self.parent_action().is_some(),
            back: history.is_some_and(|history| !history.back.is_empty()),
            forward: history.is_some_and(|history| !history.forward.is_empty()),
        }
    }
}

impl ControlCenterApp {
    pub(crate) fn navigate_history(&mut self, direction: ExplorerNavigation) {
        if self.collaboration_inviting() {
            return;
        }
        let Some((account, current)) = self.explorer.navigation_location() else {
            return;
        };
        if direction == ExplorerNavigation::Up {
            if let Some(action) = self.explorer.parent_action() {
                self.apply_action(action);
            }
            return;
        }
        let Some(location) = self
            .explorer
            .navigation
            .get_mut(&account)
            .and_then(|history| history.step(current, direction))
        else {
            return;
        };
        self.explorer.last_item_click = None;
        self.explorer.favorite_open_request = None;
        let session = self.explorer.sessions.entry(account).or_default();
        session.clear_selection();
        session.search_query.clear();
        match location {
            Location::Drive(scope, crumbs) => {
                session.scope = scope;
                session.breadcrumbs = crumbs;
                if let Some(folder) = session.breadcrumbs.last().map(|(id, _)| *id) {
                    self.navigate_explorer_folder(account, folder);
                }
            }
            Location::Favorites(folder) => {
                self.switch_explorer_scope(account, ExplorerScope::Favorites);
                let view = self.explorer.favorites.entry(account).or_default();
                let folder = folder.filter(|id| {
                    view.items
                        .iter()
                        .any(|item| item.id == *id && item.is_folder())
                });
                self.handle_favorite(FavoriteAction::Navigate(folder));
            }
            Location::Trash(crumbs) => {
                session.scope = ExplorerScope::Trash;
                session.breadcrumbs.clear();
                session.entries.clear();
                session.loaded = false;
                let view = self.explorer.trash.entry(account).or_default();
                view.crumbs = crumbs;
                view.items.clear();
                view.selection.select(None);
                self.refresh_trash(account, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_history_retains_only_the_latest_sixty_four_visits() {
        let mut history = History::default();
        for id in 1..=65 {
            history.visit(Location::Favorites(Some(id)));
        }
        let mut current = Location::Favorites(Some(66));
        for id in (2..=65).rev() {
            current = history.step(current, ExplorerNavigation::Back).unwrap();
            assert_eq!(current, Location::Favorites(Some(id)));
        }
        assert!(history.step(current, ExplorerNavigation::Back).is_none());
    }
}

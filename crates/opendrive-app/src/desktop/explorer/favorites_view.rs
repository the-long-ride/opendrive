//! Favorites selection, folder paths, and eligible destinations.

use super::scope_selection::ScopeSelection;
use opendrive_store::{Favorite, FavoriteId};

#[derive(Debug, Clone, Default)]
pub(super) struct FavoritesView {
    pub(super) folder: Option<FavoriteId>,
    pub(super) selection: ScopeSelection<FavoriteId>,
    pub(super) items: Vec<Favorite>,
    pub(super) error: Option<String>,
}

impl FavoritesView {
    pub(super) fn visible_items(&self) -> impl Iterator<Item = &Favorite> {
        self.items
            .iter()
            .filter(|item| item.parent_id == self.folder)
    }

    pub(super) fn visible_ids(&self) -> Vec<FavoriteId> {
        self.visible_items().map(|item| item.id).collect()
    }

    pub(super) fn breadcrumbs(&self, folder: FavoriteId) -> Vec<&Favorite> {
        let mut path = Vec::new();
        let mut parent = Some(folder);
        for _ in 0..self.items.len() {
            let Some(item) = self.items.iter().find(|item| Some(item.id) == parent) else {
                break;
            };
            path.push(item);
            parent = item.parent_id;
        }
        path.reverse();
        path
    }

    pub(super) fn destinations(&self, exclude: &[FavoriteId]) -> Vec<(Option<FavoriteId>, String)> {
        let mut paths = vec![(None, "Favorites".into())];
        for folder in self.items.iter().filter(|item| item.is_folder()) {
            let path = self.breadcrumbs(folder.id);
            if path.iter().any(|ancestor| exclude.contains(&ancestor.id)) {
                continue;
            }
            let label = path
                .iter()
                .map(|folder| folder.name.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            paths.push((Some(folder.id), label));
        }
        paths
    }
}

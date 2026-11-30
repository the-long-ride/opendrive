//! Account-local Favorites and navigation to their Drive targets.

use crate::runtime::bridge::Bridge;
use crate::runtime::bridge_types::str_err;
use crate::runtime::explorer_helpers::{block_on_rt, node_to_entry_for};
use crate::runtime::explorer_ops::ExplorerEntry;
use opendrive_store::{Favorite, FavoriteId, Store};
use opendrive_sync::{NodeId, SyncError, SHARED_WITH_ME_DRIVE_ID};
use std::collections::HashSet;
use uuid::Uuid;

const MISSING_FAVORITE: &str = "Favorite not found";
const MISSING_TARGET: &str = "The favorite target is no longer available in Google Drive";

impl Bridge {
    pub fn explorer_favorites(&self, account: Uuid) -> Result<Vec<Favorite>, String> {
        self.with_favorites(account, |store| store.list_favorites(account))
    }

    pub fn explorer_create_favorite_folder(
        &self,
        account: Uuid,
        parent: Option<FavoriteId>,
        name: &str,
    ) -> Result<FavoriteId, String> {
        self.with_favorites(account, |store| {
            store.create_favorite(account, parent, name, None)
        })
    }

    pub fn explorer_add_favorite(
        &self,
        account: Uuid,
        parent: Option<FavoriteId>,
        node_id: NodeId,
        name: &str,
    ) -> Result<FavoriteId, String> {
        let node = self.collaboration_item(account, node_id)?;
        self.with_favorites(account, |store| {
            store.create_favorite(account, parent, name, Some(&node.drive_id))
        })
    }

    pub fn explorer_rename_favorite(
        &self,
        account: Uuid,
        id: FavoriteId,
        name: &str,
    ) -> Result<(), String> {
        self.mutate_favorite(account, |store| store.rename_favorite(account, id, name))
    }

    pub fn explorer_move_favorite(
        &self,
        account: Uuid,
        id: FavoriteId,
        parent: Option<FavoriteId>,
    ) -> Result<(), String> {
        self.mutate_favorite(account, |store| store.move_favorite(account, id, parent))
    }

    pub fn explorer_remove_favorite(&self, account: Uuid, id: FavoriteId) -> Result<(), String> {
        self.mutate_favorite(account, |store| store.remove_favorite(account, id))
    }

    pub(crate) fn explorer_move_favorites(
        &self,
        account: Uuid,
        ids: &[FavoriteId],
        parent: Option<FavoriteId>,
    ) -> Result<(), String> {
        self.with_favorites(account, |store| store.move_favorites(account, ids, parent))
    }

    pub(crate) fn explorer_remove_favorites(
        &self,
        account: Uuid,
        ids: &[FavoriteId],
    ) -> Result<(), String> {
        self.with_favorites(account, |store| store.remove_favorites(account, ids))
    }

    pub fn explorer_resolve_favorite(
        &self,
        account: Uuid,
        id: FavoriteId,
    ) -> Result<ExplorerEntry, String> {
        let favorite = self
            .with_favorites(account, |store| store.get_favorite(account, id))?
            .ok_or(MISSING_FAVORITE)?;
        let drive_id = favorite
            .target_drive_id
            .ok_or("This is a Favorites folder")?;
        let runtime = self.mounts.ensure_runtime()?;
        let node = match self.ensure_account_drive_client(account, runtime.handle()) {
            Ok(()) => block_on_rt(
                runtime.handle(),
                self.engine.resolve_explorer_drive_node(account, &drive_id),
            )
            .map_err(|error| match error {
                SyncError::NotFound => MISSING_TARGET.to_string(),
                other => str_err(other),
            })?,
            Err(error) => self
                .engine
                .store()
                .lock()
                .find_by_drive_id(account, &drive_id)
                .map_err(str_err)?
                .filter(|node| !node.trashed)
                .ok_or(error)?,
        };
        Ok(node_to_entry_for(&self.engine, node))
    }

    pub fn explorer_favorite_breadcrumbs(
        &self,
        account: Uuid,
        folder_node: NodeId,
    ) -> Result<Vec<(NodeId, String)>, String> {
        const MISSING_FOLDER: &str = "The favorite folder path is unavailable";
        self.check_favorites_account(account)?;
        let store = self.engine.store().lock();
        let mut crumbs = Vec::new();
        let mut seen = HashSet::new();
        let mut id = folder_node as i64;
        while seen.insert(id) {
            let node = store
                .get_node(id)
                .map_err(str_err)?
                .filter(|node| node.account_id == account && node.is_folder() && !node.trashed)
                .ok_or(MISSING_FOLDER)?;
            let label = match node.drive_id.as_str() {
                "root" => "My Drive",
                SHARED_WITH_ME_DRIVE_ID => "Shared with me",
                _ => {
                    crumbs.push((id as NodeId, node.effective_name().to_owned()));
                    id = node.parent_id.ok_or(MISSING_FOLDER)?;
                    continue;
                }
            };
            crumbs.push((id as NodeId, label.into()));
            crumbs.reverse();
            return Ok(crumbs);
        }
        Err(MISSING_FOLDER.into())
    }

    fn check_favorites_account(&self, account: Uuid) -> Result<(), String> {
        self.with_controller(|ctrl| {
            ctrl.accounts
                .get_account(account)
                .map(|_| ())
                .map_err(|_| "account not found".to_string())
        })
    }

    fn with_favorites<T>(
        &self,
        account: Uuid,
        op: impl FnOnce(&Store) -> opendrive_store::Result<T>,
    ) -> Result<T, String> {
        self.check_favorites_account(account)?;
        op(&self.engine.store().lock()).map_err(str_err)
    }

    fn mutate_favorite(
        &self,
        account: Uuid,
        op: impl FnOnce(&Store) -> opendrive_store::Result<bool>,
    ) -> Result<(), String> {
        self.with_favorites(account, op)?
            .then_some(())
            .ok_or_else(|| MISSING_FAVORITE.into())
    }
}

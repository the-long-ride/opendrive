//! Verify replica ancestry and choose mounted My Drive or detached Shared cache.

use crate::engine::{sync_err, SHARED_WITH_ME_DRIVE_ID};
use crate::path_time::node_rel_path_in_store;
use crate::replica_destination::{
    private_replica_cache_file, unverified_mount_path, verify_cache_outside_mount,
};
use crate::{NodeId, Result, SyncEngine, SyncError};
use opendrive_store::{Node, Store};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use uuid::Uuid;

impl SyncEngine {
    /// For a mounted account, return a verified relative My Drive path, or
    /// None only for a verified item in its detached Shared with me tree.
    pub fn verified_mounted_replica_path(
        &self,
        account: Uuid,
        root: NodeId,
        node: NodeId,
    ) -> Result<Option<PathBuf>> {
        let store = self.store.lock();
        let mount_root = store
            .get_node(root as i64)
            .map_err(sync_err)?
            .filter(|entry| valid_account_root(entry, account) && entry.drive_id == "root")
            .ok_or_else(unverified_mount_path)?;
        let boundary = verified_selection_root(
            &store,
            account,
            node,
            Some(mount_root.id),
            shared_root_id(&store, account)?,
        )?;
        if boundary == mount_root.id {
            node_rel_path_in_store(&store, root, node)
                .map(Some)
                .ok_or_else(unverified_mount_path)
        } else {
            Ok(None)
        }
    }

    /// Resolve the one app-private cache file eligible to be reopened for a
    /// verified Shared with me item under an active My Drive mount.
    pub fn verified_shared_cache_file(
        &self,
        account: Uuid,
        node: NodeId,
        cache: &Path,
        mount_root: &Path,
    ) -> Result<PathBuf> {
        let store = self.store.lock();
        verified_selection_root(
            &store,
            account,
            node,
            None,
            shared_root_id(&store, account)?,
        )?;
        let entry = store
            .get_node(node as i64)
            .map_err(sync_err)?
            .ok_or(SyncError::NotFound)?;
        drop(store);
        verify_cache_outside_mount(&cache.join("files"), mount_root)?;
        Ok(private_replica_cache_file(cache, &entry))
    }
}

fn valid_account_root(node: &Node, account: Uuid) -> bool {
    node.account_id == account && !node.trashed && node.is_folder() && node.parent_id == Some(0)
}

fn shared_root_id(store: &Store, account: Uuid) -> Result<Option<i64>> {
    Ok(store
        .find_by_drive_id(account, SHARED_WITH_ME_DRIVE_ID)
        .map_err(sync_err)?
        .filter(|root| valid_account_root(root, account))
        .map(|root| root.id))
}

fn verified_selection_root(
    store: &Store,
    account: Uuid,
    node: NodeId,
    mount: Option<i64>,
    shared: Option<i64>,
) -> Result<i64> {
    let mut seen = HashSet::new();
    let mut cursor = node as i64;
    while cursor > 0 && seen.insert(cursor) {
        let entry = store
            .get_node(cursor)
            .map_err(sync_err)?
            .filter(|entry| entry.account_id == account && !entry.trashed)
            .ok_or_else(unverified_mount_path)?;
        if cursor != node as i64 && !entry.is_folder() {
            return Err(unverified_mount_path());
        }
        if Some(cursor) == mount || Some(cursor) == shared {
            return Ok(cursor);
        }
        cursor = entry.parent_id.unwrap_or(0);
    }
    Err(unverified_mount_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_child(
        engine: &SyncEngine,
        template: NodeId,
        parent: NodeId,
        name: &str,
        kind: &str,
    ) -> NodeId {
        let store = engine.store.lock();
        let mut child = store.get_node(template as i64).unwrap().unwrap();
        child.id = store.reserve_node_id().unwrap();
        child.parent_id = Some(parent as i64);
        child.name = name.into();
        child.display_name = name.into();
        child.drive_id = name.into();
        child.kind = kind.into();
        store.upsert_node(&child).unwrap();
        child.id as NodeId
    }

    #[test]
    fn mounted_selection_rejects_foreign_or_nonfolder_ancestors() {
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Mine").unwrap();
        let foreign = engine.seed_root_account(Uuid::new_v4(), "Other").unwrap();
        let shared = engine.seed_shared_with_me_root(account).unwrap();
        let foreign_parent = add_child(&engine, foreign, root, "foreign_parent", "folder");
        let wrong_mount = add_child(&engine, root, foreign_parent, "own_leaf", "file");
        assert!(engine.node_rel_path(root, wrong_mount).is_some());
        assert!(engine
            .verified_mounted_replica_path(account, root, wrong_mount)
            .is_err());

        let nonfolder = add_child(&engine, root, shared, "file_parent", "file");
        let wrong_shared = add_child(&engine, root, nonfolder, "invalid_shared", "file");
        assert!(engine.node_rel_path(shared, wrong_shared).is_some());
        assert!(engine
            .verified_mounted_replica_path(account, root, wrong_shared)
            .is_err());
    }

    #[test]
    fn disconnected_cycles_and_trashed_ancestors_have_no_mount_or_shared_destination() {
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Mine").unwrap();
        let parent = add_child(&engine, root, root, "parent", "folder");
        let leaf = add_child(&engine, root, parent, "file", "file");
        let temp = tempfile::tempdir().unwrap();
        let mut ancestor = engine.get_node(parent).unwrap().unwrap();
        for link in [None, Some(parent as i64), Some(0), Some(99999)] {
            ancestor.parent_id = link;
            engine.store().lock().upsert_node(&ancestor).unwrap();
            assert!(engine.node_rel_path(root, leaf).is_none());
            assert!(engine
                .verified_mounted_replica_path(account, root, leaf)
                .is_err());
            assert!(engine
                .verified_shared_cache_file(account, leaf, &temp.path().join("cache"), temp.path())
                .is_err());
        }
        ancestor.parent_id = Some(root as i64);
        ancestor.trashed = true;
        engine.store().lock().upsert_node(&ancestor).unwrap();
        assert!(engine
            .verified_mounted_replica_path(account, root, leaf)
            .is_err());
        assert!(engine
            .verified_mounted_replica_path(account, parent, leaf)
            .is_err());
        assert!(!temp.path().join("cache").exists());
    }

    #[cfg(unix)]
    #[test]
    fn non_component_names_do_not_create_synthetic_local_subtrees() {
        let engine = SyncEngine::new(Store::open_in_memory().unwrap());
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Drive").unwrap();
        for raw in ["..", "a/b", "/outside", "a/", "."] {
            let node = add_child(&engine, root, root, raw, "folder");
            assert!(engine.node_rel_path(root, node).is_none());
            assert!(engine
                .verified_mounted_replica_path(account, root, node)
                .is_err());
        }
        assert!(engine.placeholder_folder_rel_paths(root).is_empty());
        assert!(engine.local_reconcile_entries(root).is_empty());
    }
}

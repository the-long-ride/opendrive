//! Explorer listing and replica download (`sync_down_node`) operations.

use crate::engine::{sync_err, SyncEngine, SHARED_WITH_ME_DRIVE_ID};
use crate::replica_destination::{unverified_mount_path, ReplicaDestination};
use crate::{NodeId, ReplicaMountGuard, Result, SyncError};
use opendrive_store::{Node, NodeState};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SyncSummary {
    pub downloaded_files: usize,
    pub uploaded_files: usize,
    pub cleared_files: usize,
    pub bytes_transferred: u64,
}

impl SyncEngine {
    pub fn list_cached_children(&self, folder_node: NodeId) -> Result<Vec<Node>> {
        let rows = self
            .store
            .lock()
            .list_children_sorted(folder_node as i64)
            .map_err(sync_err)?;
        Ok(rows.into_iter().filter(|c| !c.trashed).collect())
    }

    pub async fn list_explorer_nodes(
        &self,
        account_id: Uuid,
        folder_node: NodeId,
        force_refresh: bool,
    ) -> Result<Vec<Node>> {
        let (folder, children) = {
            let store = self.store.lock();
            let folder = store
                .get_node(folder_node as i64)
                .map_err(sync_err)?
                .ok_or(SyncError::NotFound)?;
            let children = store
                .list_children_sorted(folder_node as i64)
                .map_err(sync_err)?;
            (folder, children)
        };
        if folder.account_id != account_id || folder.trashed {
            return Err(SyncError::NotFound);
        }
        let visible = |node: &Node| node.account_id == account_id && !node.trashed;
        let is_root = folder.drive_id == "root";
        let is_swm = folder.drive_id == SHARED_WITH_ME_DRIVE_ID;
        let is_empty_root = is_root && children.is_empty();
        let must_hydrate = force_refresh
            || is_empty_root
            || ((folder.state == NodeState::Placeholder || is_swm) && children.is_empty());
        if must_hydrate {
            self.hydrate_folder(account_id, folder_node).await?;
        } else if (is_root || is_swm) && self.drive_client_for(account_id).is_ok() {
            if self.hydrate_folder(account_id, folder_node).await.is_err() {
                return Ok(children.into_iter().filter(visible).collect());
            }
        } else {
            return Ok(children.into_iter().filter(visible).collect());
        }
        {
            let store = self.store.lock();
            let _ = store.update_node_state(folder_node as i64, NodeState::Cached, None);
        }
        Ok(self
            .list_cached_children(folder_node)?
            .into_iter()
            .filter(visible)
            .collect())
    }

    pub async fn sync_down_node(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        node_id: NodeId,
        local_account_root: Option<&Path>,
        cache_dir: &Path,
    ) -> Result<(SyncSummary, Option<PathBuf>)> {
        self.sync_down_guarded(
            account_id,
            root_node,
            node_id,
            local_account_root,
            cache_dir,
            None,
        )
        .await
    }

    pub async fn sync_down_guarded(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        node_id: NodeId,
        local_root: Option<&Path>,
        cache_dir: &Path,
        mount: Option<&dyn ReplicaMountGuard>,
    ) -> Result<(SyncSummary, Option<PathBuf>)> {
        let node = self.sync_down_source(account_id, node_id)?;
        let rel = if mount.is_some() {
            if local_root.is_none() {
                return Err(unverified_mount_path());
            }
            self.verified_mounted_replica_path(account_id, root_node, node_id)?
        } else {
            self.node_rel_path(root_node, node_id)
        };
        let root = local_root.filter(|_| rel.is_some());
        let destination = ReplicaDestination {
            root,
            cache: cache_dir,
            mount,
            shared_mount_root: local_root.filter(|_| mount.is_some() && rel.is_none()),
        };
        let _ = destination.verify_selection(self, account_id, root_node, node_id)?;
        if node.is_folder() {
            let mut summary = SyncSummary::default();
            self.sync_down_folder_rec(account_id, root_node, node_id, destination, &mut summary)
                .await?;
            return Ok((summary, root.zip(rel).map(|(r, p)| r.join(p))));
        }
        if node.is_native_doc() || node.kind == "shortcut" {
            return Ok((SyncSummary::default(), None));
        }
        self.sync_down_file(&node, root_node, destination).await
    }

    pub(crate) fn sync_down_source(&self, account_id: Uuid, node_id: NodeId) -> Result<Node> {
        self.get_node(node_id)?
            .filter(|node| node.account_id == account_id && !node.trashed)
            .ok_or(SyncError::NotFound)
    }

    async fn sync_down_folder_rec(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        folder_id: NodeId,
        destination: ReplicaDestination<'_>,
        summary: &mut SyncSummary,
    ) -> Result<()> {
        let mut stack = vec![folder_id];
        let mut completed_dirs = Vec::new();
        while let Some(dir_id) = stack.pop() {
            let folder = self.sync_down_source(account_id, dir_id)?;
            let _ = destination.verify_selection(self, account_id, root_node, dir_id)?;
            destination.prepare_directory(self, account_id, root_node, dir_id)?;
            // Explicit folder sync-down must not treat a partial cached listing
            // as the full tree. Local-only folders have no remote listing.
            if !folder.drive_id.is_empty() {
                self.hydrate_for_download(account_id, dir_id).await?;
            }
            let children = self.list_cached_children(dir_id)?;
            completed_dirs.push(dir_id);
            for child in children
                .into_iter()
                .filter(|child| child.account_id == account_id)
            {
                if child.is_folder() {
                    stack.push(child.id as NodeId);
                } else if child.kind == "file" {
                    let (one, _) = self.sync_down_file(&child, root_node, destination).await?;
                    summary.downloaded_files += one.downloaded_files;
                    summary.bytes_transferred += one.bytes_transferred;
                }
            }
        }
        for &dir in &completed_dirs {
            let _ = destination.verify_selection(self, account_id, root_node, dir)?;
        }
        let store = self.store.lock();
        for dir in completed_dirs {
            store
                .update_node_state(dir as i64, NodeState::Cached, Some(true))
                .map_err(sync_err)?;
        }
        Ok(())
    }
}

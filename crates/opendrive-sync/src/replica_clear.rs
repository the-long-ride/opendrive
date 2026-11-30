//! Verified local replica clearing (`sync_up_and_clear_local`) honoring Safety Invariant #3.

use crate::engine::{sync_err, SyncEngine};
use crate::replica_ops::SyncSummary;
use crate::replica_paths::{pick_upload_source, remove_regular_non_reparse, replica_stamp};
use crate::replica_upload::node_from_drive_file;
use crate::{NodeId, Result, SyncError};
use opendrive_store::{Node, NodeState};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct ClearTargets {
    pub(crate) files: Vec<Node>,
    pub(crate) folders: Vec<i64>,
}

pub(crate) struct VerifiedTarget {
    id: i64,
    local_replica: Option<PathBuf>,
    cache_path: Option<String>,
    local_stamp: Option<(u64, SystemTime)>,
}

impl SyncEngine {
    pub async fn sync_up_node(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        node_id: NodeId,
        local_account_root: Option<&Path>,
    ) -> Result<SyncSummary> {
        let mut summary = SyncSummary::default();
        summary.uploaded_files += self.flush_account_uploads(account_id).await?;
        let targets = self.collect_clear_targets(account_id, node_id)?;
        let (phase1, _) = self
            .sync_up_targets_verified(
                account_id,
                root_node,
                targets.files,
                local_account_root,
                false,
            )
            .await?;
        summary.uploaded_files += phase1.uploaded_files;
        summary.bytes_transferred += phase1.bytes_transferred;
        Ok(summary)
    }

    pub async fn sync_up_and_clear_local(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        node_id: NodeId,
        local_account_root: Option<&Path>,
    ) -> Result<SyncSummary> {
        let mut summary = SyncSummary::default();
        summary.uploaded_files += self.flush_account_uploads(account_id).await?;
        let targets = self.collect_clear_targets(account_id, node_id)?;
        let (phase1, verified) = self
            .sync_up_targets_verified(
                account_id,
                root_node,
                targets.files,
                local_account_root,
                false,
            )
            .await?;
        summary.uploaded_files += phase1.uploaded_files;
        summary.bytes_transferred += phase1.bytes_transferred;

        self.clear_verified(summary, verified, targets.folders, true)
    }

    // Remove local replicas and state only after Drive verification.
    pub(crate) fn clear_verified(
        &self,
        mut summary: SyncSummary,
        verified: Vec<VerifiedTarget>,
        folders: Vec<i64>,
        finish_all_node_uploads: bool,
    ) -> Result<SyncSummary> {
        if verified.iter().any(|target| {
            target.local_replica.as_deref().and_then(replica_stamp) != target.local_stamp
        }) {
            return Err(SyncError::Io("local replica changed during sync".into()));
        }
        for VerifiedTarget {
            id,
            local_replica,
            cache_path,
            ..
        } in verified
        {
            if let Some(ref p) = local_replica {
                remove_regular_non_reparse(p);
            }
            if let Some(ref cp) = cache_path {
                remove_regular_non_reparse(Path::new(cp));
            }
            if let Some(ref staging) = *self.staging.lock() {
                let _ = staging.remove(id);
            }
            {
                let store = self.store.lock();
                store.clear_node_cache_state(id).map_err(sync_err)?;
                if finish_all_node_uploads {
                    let _ = store.mark_node_uploads_done(id);
                }
            }
            self.evict_node_stream_chunks(id as NodeId);
            summary.cleared_files += 1;
        }
        for folder_id in folders {
            let _ =
                self.store
                    .lock()
                    .update_node_state(folder_id, NodeState::Placeholder, Some(false));
        }
        Ok(summary)
    }

    pub(crate) async fn sync_up_targets_verified(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        files: Vec<Node>,
        local_account_root: Option<&Path>,
        verify_existing: bool,
    ) -> Result<(SyncSummary, Vec<VerifiedTarget>)> {
        let client = self.drive_client_for(account_id)?;
        let mut summary = SyncSummary::default();
        let mut verified = Vec::with_capacity(files.len());
        for file_node in files {
            let local_replica = local_account_root.and_then(|r| {
                self.node_rel_path(root_node, file_node.id as NodeId)
                    .map(|rel| r.join(rel))
            });
            let local_stamp = local_replica.as_deref().and_then(replica_stamp);
            let cache_path = self
                .store
                .lock()
                .get_cache_path(file_node.id)
                .map_err(sync_err)?;
            let staged_bytes = self
                .staging
                .lock()
                .as_ref()
                .and_then(|s| s.read_all(file_node.id).ok())
                .filter(|b| !b.is_empty());
            if let Some(data) = pick_upload_source(
                &file_node,
                staged_bytes,
                local_replica.as_deref(),
                cache_path.as_deref().map(Path::new),
            )? {
                let parent_drive = file_node
                    .parent_id
                    .and_then(|pid| self.node_drive_id(pid as NodeId).ok())
                    .unwrap_or_else(|| "root".into());
                let df = self
                    .upload_bytes_verified(
                        &client,
                        &file_node.drive_id,
                        &file_node.name,
                        &parent_drive,
                        &data,
                    )
                    .await?;
                let total = data.len() as u64;
                let mut updated = node_from_drive_file(
                    file_node.id,
                    account_id,
                    file_node.parent_id.unwrap_or(0),
                    &file_node.kind,
                    &df,
                    total,
                );
                updated.state = NodeState::Cached;
                self.store.lock().upsert_node(&updated).map_err(sync_err)?;
                summary.uploaded_files += 1;
                summary.bytes_transferred += total;
            } else if file_node.drive_id.is_empty() {
                return Err(SyncError::Other(
                    "cannot clear local replica without verified remote drive_id".into(),
                ));
            } else if verify_existing {
                let remote = client
                    .file_metadata(&file_node.drive_id)
                    .await
                    .map_err(sync_err)?;
                if remote.trashed {
                    return Err(SyncError::NotFound);
                }
            }
            verified.push(VerifiedTarget {
                id: file_node.id,
                local_replica,
                cache_path,
                local_stamp,
            });
        }
        Ok((summary, verified))
    }

    pub(crate) fn collect_clear_targets(
        &self,
        account: Uuid,
        node_id: NodeId,
    ) -> Result<ClearTargets> {
        let store = self.store.lock();
        let root = store
            .get_node(node_id as i64)
            .map_err(sync_err)?
            .ok_or(SyncError::NotFound)?;
        if root.account_id != account || root.trashed {
            return Err(SyncError::NotFound);
        }
        let mut out = ClearTargets::default();
        if !root.is_folder() {
            out.files.push(root);
            return Ok(out);
        }
        let mut stack = vec![root.id];
        while let Some(fid) = stack.pop() {
            out.folders.push(fid);
            for child in store.list_children(fid).map_err(sync_err)? {
                if child.account_id != account {
                    return Err(SyncError::NotFound);
                }
                if child.trashed {
                    continue;
                }
                if child.is_folder() {
                    stack.push(child.id);
                } else if child.kind == "file" {
                    out.files.push(child);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_local_replica_blocks_cleanup_for_the_verified_selection() {
        let dir = std::env::temp_dir().join(format!("od-clear-generation-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("first");
        let second = dir.join("second");
        for path in [&first, &second] {
            std::fs::write(path, b"verified").unwrap();
        }
        let verified = [&first, &second]
            .into_iter()
            .enumerate()
            .map(|(index, path)| VerifiedTarget {
                id: index as i64 + 1,
                local_stamp: replica_stamp(path),
                local_replica: Some(path.to_path_buf()),
                cache_path: None,
            })
            .collect();
        std::fs::write(&second, b"edited during sync").unwrap();
        let engine = SyncEngine::new(opendrive_store::Store::open_in_memory().unwrap());
        assert!(matches!(
            engine.clear_verified(SyncSummary::default(), verified, Vec::new(), false),
            Err(SyncError::Io(_))
        ));
        assert_eq!(std::fs::read(&first).unwrap(), b"verified");
        assert_eq!(std::fs::read(&second).unwrap(), b"edited during sync");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

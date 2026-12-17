//! Materialize an individual replica without replacing unrelated local data.

use crate::engine::{sync_err, SyncEngine};
use crate::replica_destination::{
    local_error, private_replica_cache_file, unverified_mount_path, ReplicaDestination,
};
use crate::replica_ops::SyncSummary;
use crate::stream_cache::STREAM_CHUNK_BYTES;
use crate::{NodeId, Result, SyncError};
use opendrive_store::{now_ms, Node, NodeState};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

#[cfg(windows)]
#[path = "replica_download_file/windows_path.rs"]
mod windows_path;

impl SyncEngine {
    pub(crate) async fn sync_down_file(
        &self,
        node: &Node,
        root_node: NodeId,
        destination: ReplicaDestination<'_>,
    ) -> Result<(SyncSummary, Option<PathBuf>)> {
        let node_id = node.id as NodeId;
        let _lock = self.node_write_lock(node_id).lock_owned().await;
        let node = self.sync_down_source(node.account_id, node_id)?;
        let rel = destination.verify_selection(self, node.account_id, root_node, node_id)?;
        if matches!(node.state, NodeState::Dirty | NodeState::Conflict) {
            return Err(SyncError::Io(
                "Local changes are pending. Sync up or resolve the conflict first.".into(),
            ));
        }
        let local_path = match destination.root {
            Some(root) => {
                let parent = node.parent_id.ok_or(SyncError::NotFound)? as NodeId;
                destination.prepare_directory(self, node.account_id, root_node, parent)?;
                root.join(rel.ok_or_else(unverified_mount_path)?)
            }
            None => {
                let cache = destination.cache.join("files");
                fs::create_dir_all(&cache).map_err(|e| local_error("prepare download cache", e))?;
                let meta = fs::symlink_metadata(&cache)
                    .map_err(|e| local_error("inspect download cache", e))?;
                if !meta.is_dir()
                    || meta.file_type().is_symlink()
                    || crate::is_reparse_point(&cache)
                {
                    return Err(SyncError::Io(
                        "Download cache is not a regular directory.".into(),
                    ));
                }
                private_replica_cache_file(destination.cache, &node)
            }
        };
        let expected = node.size.max(0) as u64;
        let existing = match fs::symlink_metadata(&local_path) {
            Ok(meta) => Some(meta),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(local_error("inspect download destination", e)),
        };
        if let Some(meta) = existing {
            if meta.is_file()
                && !meta.file_type().is_symlink()
                && crate::is_reparse_point(&local_path)
            {
                self.hydrate_existing_placeholder(
                    destination,
                    root_node,
                    &node,
                    &local_path,
                    expected,
                )?;
            } else {
                let same_cached_path = node.state == NodeState::Cached
                    && self
                        .store
                        .lock()
                        .get_cache_path(node.id)
                        .map_err(sync_err)?
                        .is_some_and(|path| Path::new(&path) == local_path);
                if same_cached_path
                    && meta.is_file()
                    && meta.len() == expected
                    && !meta.file_type().is_symlink()
                    && !crate::is_reparse_point(&local_path)
                {
                    return Ok((SyncSummary::default(), Some(local_path)));
                }
                return Err(SyncError::Io(
                    "A different local item already exists at the download destination; it was not replaced.".into(),
                ));
            }
        } else {
            #[cfg(windows)]
            let extended_path = windows_path::extended_replica_path(&local_path)
                .map_err(|e| local_error("prepare extended replica path", e))?;
            #[cfg(windows)]
            let commit_path = extended_path.as_path();
            #[cfg(not(windows))]
            let commit_path = local_path.as_path();
            let parent = commit_path.parent().ok_or(SyncError::NotFound)?;
            let mut staged = tempfile::Builder::new()
                .prefix(".opendrive-")
                .suffix(".tmp")
                .tempfile_in(parent)
                .map_err(|e| local_error("create download staging file", e))?;
            let actual = self
                .write_node_chunks_to_tmp(node_id, expected, staged.as_file_mut())
                .await?;
            if actual != expected {
                return Err(SyncError::Io(
                    "Drive returned an incomplete download; no file was replaced.".into(),
                ));
            }
            let current =
                destination.verify_selection(self, node.account_id, root_node, node_id)?;
            if let Some(root) = destination.root {
                if current.map(|rel| root.join(rel)).as_ref() != Some(&local_path) {
                    return Err(unverified_mount_path());
                }
                destination.prepare_directory(
                    self,
                    node.account_id,
                    root_node,
                    node.parent_id.ok_or(SyncError::NotFound)? as NodeId,
                )?;
            }
            let created = staged.persist_noclobber(commit_path).map_err(|e| {
                local_error("commit download without replacing local files", e.error)
            })?;
            if let Some(mount) = destination.mount.filter(|_| destination.root.is_some()) {
                mount.register_created_file(&created, node_id);
            }
        }
        let _ = destination.verify_selection(self, node.account_id, root_node, node_id)?;
        let bytes_written = expected;
        let mut updated = node.clone();
        updated.state = NodeState::Cached;
        updated.pinned = true;
        updated.last_access_ms = now_ms();
        let store = self.store.lock();
        store
            .set_cache_entry(
                node.id,
                &local_path.to_string_lossy(),
                bytes_written as i64,
                true,
            )
            .map_err(sync_err)?;
        store.upsert_node(&updated).map_err(sync_err)?;
        Ok((
            SyncSummary {
                downloaded_files: 1,
                bytes_transferred: bytes_written,
                ..SyncSummary::default()
            },
            Some(local_path),
        ))
    }

    fn hydrate_existing_placeholder(
        &self,
        destination: ReplicaDestination<'_>,
        root_node: NodeId,
        node: &Node,
        path: &Path,
        expected: u64,
    ) -> Result<()> {
        let mount = destination
            .mount
            .filter(|_| destination.root.is_some())
            .ok_or_else(|| {
                SyncError::Io("Cannot verify the existing cloud placeholder in this mount.".into())
            })?;
        let node_id = node.id as NodeId;
        let _ = destination.verify_selection(self, node.account_id, root_node, node_id)?;
        mount.hydrate_cloud_file(path, node_id, expected)
    }

    async fn write_node_chunks_to_tmp(
        &self,
        node_id: NodeId,
        size: u64,
        f: &mut std::fs::File,
    ) -> Result<u64> {
        if size == 0 {
            let data = self.read_cached_range(node_id, 0, 0, 0).await?;
            if !data.is_empty() {
                f.write_all(&data)
                    .map_err(|e| SyncError::Io(e.to_string()))?;
            }
            f.flush().map_err(|e| SyncError::Io(e.to_string()))?;
            return Ok(data.len() as u64);
        }
        let mut offset = 0u64;
        let mut total = 0u64;
        while offset < size {
            let req_len = (size - offset).min(STREAM_CHUNK_BYTES) as u32;
            let chunk = self.read_cached_range(node_id, offset, req_len, 2).await?;
            if chunk.is_empty() {
                break;
            }
            f.write_all(&chunk)
                .map_err(|e| SyncError::Io(e.to_string()))?;
            offset += chunk.len() as u64;
            total += chunk.len() as u64;
        }
        f.flush().map_err(|e| SyncError::Io(e.to_string()))?;
        Ok(total)
    }
}

#[cfg(test)]
mod tests;

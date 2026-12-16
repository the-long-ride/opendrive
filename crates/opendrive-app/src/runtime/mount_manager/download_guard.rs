//! Bind a sync-down to one mounted account, not merely a reusable path string.

use super::MountManager;
use opendrive_sync::{NodeId, ReplicaMountGuard, SyncError};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) struct DownloadMount<'a> {
    manager: &'a MountManager,
    account: Uuid,
    generation: Uuid,
    root: PathBuf,
    canonical_root: PathBuf,
}

impl DownloadMount<'_> {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

impl MountManager {
    pub(crate) fn download_mount(
        &self,
        account: Uuid,
    ) -> Result<Option<DownloadMount<'_>>, String> {
        let mounted = self.mounted.lock().expect("mounted lock");
        let Some(current) = mounted.get(&account) else {
            return Ok(None);
        };
        let canonical_root = fs::canonicalize(&current.path)
            .map_err(|_| "Drive mount is no longer available. Reconnect and retry.".to_string())?;
        Ok(Some(DownloadMount {
            manager: self,
            account,
            generation: current.generation,
            root: current.path.clone(),
            canonical_root,
        }))
    }
}

impl ReplicaMountGuard for DownloadMount<'_> {
    fn is_active(&self) -> bool {
        let mounted = self.manager.mounted.lock().expect("mounted lock");
        mounted
            .get(&self.account)
            .is_some_and(|m| m.generation == self.generation)
            && fs::canonicalize(&self.root).is_ok_and(|path| path == self.canonical_root)
    }
    fn owns_cloud_directory(&self, path: &Path, node: NodeId, sync_root: bool) -> bool {
        self.manager
            .backend
            .owns_cloud_directory(path, node, sync_root)
    }
    fn hydrate_cloud_file(
        &self,
        path: &Path,
        node: NodeId,
        size: u64,
    ) -> opendrive_sync::Result<()> {
        self.manager
            .backend
            .hydrate_cloud_file(path, node, size)
            .map_err(SyncError::Io)
    }
    fn register_created_file(&self, file: &File, node: NodeId) {
        self.manager.backend.register_created_file(file, node);
    }
}

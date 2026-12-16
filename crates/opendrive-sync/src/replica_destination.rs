//! Filesystem boundary for explicit sync-down. A mounted root must remain live.

use crate::{NodeId, Result, SyncEngine, SyncError};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;

pub trait ReplicaMountGuard: Sync {
    fn is_active(&self) -> bool;
    fn owns_cloud_directory(&self, path: &Path, node: NodeId, sync_root: bool) -> bool;
    fn hydrate_cloud_file(&self, path: &Path, node: NodeId, size: u64) -> Result<()>;
    fn register_created_file(&self, _: &File, _: NodeId) {}
}

#[derive(Clone, Copy)]
pub(crate) struct ReplicaDestination<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) cache: &'a Path,
    pub(crate) mount: Option<&'a dyn ReplicaMountGuard>,
}

impl ReplicaDestination<'_> {
    pub(crate) fn verify_mount(&self) -> Result<()> {
        if let Some(mount) = self.mount {
            if !mount.is_active() {
                return Err(SyncError::Io(
                    "Drive mount is no longer available. Reconnect and retry.".into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn prepare_directory(
        self,
        engine: &SyncEngine,
        root_node: NodeId,
        directory: NodeId,
    ) -> Result<()> {
        let Some(root) = self.root else {
            return Ok(());
        };
        self.verify_mount()?;
        if self.mount.is_none() {
            fs::create_dir_all(root).map_err(|e| local_error("prepare replica root", e))?;
        }
        self.check_directory(root, root_node, true)?;
        let mut current = directory as i64;
        let mut ancestry = Vec::new();
        let mut visited = std::collections::HashSet::new();
        while current != root_node as i64 {
            if !visited.insert(current) || current <= 0 {
                return Err(SyncError::NotFound);
            }
            let node = engine
                .get_node(current as NodeId)?
                .ok_or(SyncError::NotFound)?;
            let rel = engine
                .node_rel_path(root_node, node.id as NodeId)
                .ok_or(SyncError::NotFound)?;
            ancestry.push((rel, node.id as NodeId));
            current = node.parent_id.ok_or(SyncError::NotFound)?;
        }
        for (rel, id) in ancestry.into_iter().rev() {
            self.verify_mount()?;
            let path = root.join(rel);
            if let Err(error) = fs::create_dir(&path) {
                if error.kind() != ErrorKind::AlreadyExists {
                    return Err(local_error("prepare local folder", error));
                }
            }
            self.check_directory(&path, id, false)?;
        }
        Ok(())
    }

    fn check_directory(&self, path: &Path, node: NodeId, sync_root: bool) -> Result<()> {
        let info = fs::symlink_metadata(path).map_err(|e| local_error("inspect sync folder", e))?;
        if !info.is_dir()
            || info.file_type().is_symlink()
            || (crate::is_reparse_point(path)
                && !self
                    .mount
                    .is_some_and(|m| m.owns_cloud_directory(path, node, sync_root)))
        {
            return Err(SyncError::Io(
                "Sync folder is not a verified local directory.".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) fn local_error(step: &str, err: std::io::Error) -> SyncError {
    SyncError::Io(format!("{step}: {err}"))
}

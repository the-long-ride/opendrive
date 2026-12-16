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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::mount_manager::MountedAccount;

    fn remember_mount(manager: &MountManager, account: Uuid, root: &Path) {
        manager.mounted.lock().unwrap().insert(
            account,
            MountedAccount {
                path: root.to_owned(),
                generation: Uuid::new_v4(),
                folder: "Drive".to_owned(),
                poller: tokio::spawn(std::future::pending::<()>()),
                _conn: Box::new(()),
            },
        );
    }

    #[tokio::test]
    async fn a_download_lease_cannot_survive_remount_or_root_loss() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("mount");
        fs::create_dir(&root).unwrap();
        let account = Uuid::new_v4();
        let manager = MountManager::new_null();
        assert!(manager.download_mount(account).unwrap().is_none());

        remember_mount(&manager, account, &root);
        let lease = manager.download_mount(account).unwrap().unwrap();
        assert_eq!(lease.root(), root);
        assert!(lease.is_active());
        assert!(!lease.owns_cloud_directory(&root, 1, true));
        assert!(matches!(
            lease.hydrate_cloud_file(&root.join("report.txt"), 2, 4),
            Err(SyncError::Io(ref message)) if message.contains("cannot be verified"),
        ));

        // A new mount at the same path is a different owner for this operation.
        remember_mount(&manager, account, &root);
        assert!(!lease.is_active());
        let latest = manager.download_mount(account).unwrap().unwrap();
        assert!(latest.is_active());

        fs::remove_dir(&root).unwrap();
        assert!(!latest.is_active());
        assert!(matches!(
            manager.download_mount(account),
            Err(ref message) if message.contains("no longer available"),
        ));
        assert!(!root.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_mount_rebound_to_a_different_canonical_root_is_stale() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("mount");
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        std::os::unix::fs::symlink(&first, &root).unwrap();
        let account = Uuid::new_v4();
        let manager = MountManager::new_null();
        remember_mount(&manager, account, &root);
        let lease = manager.download_mount(account).unwrap().unwrap();
        assert!(lease.is_active());
        fs::remove_file(&root).unwrap();
        std::os::unix::fs::symlink(&second, &root).unwrap();
        assert!(!lease.is_active());
        assert!(manager
            .download_mount(account)
            .unwrap()
            .unwrap()
            .is_active());
    }
}

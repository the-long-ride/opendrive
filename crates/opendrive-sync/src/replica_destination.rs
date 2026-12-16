//! Filesystem boundary for explicit sync-down. A mounted root must remain live.

use crate::path_time::sanitize_name;
use crate::{NodeId, Result, SyncEngine, SyncError};
use opendrive_store::Node;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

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
    pub(crate) shared_mount_root: Option<&'a Path>,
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

    pub(crate) fn verify_selection(
        self,
        engine: &SyncEngine,
        account: Uuid,
        root_node: NodeId,
        node: NodeId,
    ) -> Result<Option<PathBuf>> {
        self.verify_mount()?;
        if self.mount.is_none() {
            return Ok(self
                .root
                .and_then(|_| engine.node_rel_path(root_node, node)));
        }
        let rel = engine.verified_mounted_replica_path(account, root_node, node)?;
        if self.shared_mount_root.is_some() != rel.is_none() {
            return Err(unverified_mount_path());
        }
        if let Some(root) = self.shared_mount_root {
            verify_cache_outside_mount(&self.cache.join("files"), root)?;
        }
        Ok(rel)
    }

    pub(crate) fn prepare_directory(
        self,
        engine: &SyncEngine,
        account: Uuid,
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
        let mut visited = HashSet::new();
        while current != root_node as i64 {
            if !visited.insert(current) || current <= 0 {
                return Err(SyncError::NotFound);
            }
            let node = engine
                .get_node(current as NodeId)?
                .ok_or(SyncError::NotFound)?;
            let rel = self
                .verify_selection(engine, account, root_node, node.id as NodeId)?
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

pub(crate) fn private_replica_cache_file(cache: &Path, node: &Node) -> PathBuf {
    cache
        .join("files")
        .join(format!("{}-{}", node.id, sanitize_name(&node.display_name)))
}

pub(crate) fn unverified_mount_path() -> SyncError {
    SyncError::Io("Item has no verified path in the mounted root.".into())
}

pub(crate) fn verify_cache_outside_mount(destination: &Path, mount_root: &Path) -> Result<()> {
    let root = fs::canonicalize(mount_root).map_err(|e| local_error("inspect Drive mount", e))?;
    let cache_root = destination.parent().ok_or_else(unverified_mount_path)?;
    if let Some(info) = cache_directory_metadata(cache_root)? {
        verify_regular_cache_directory(cache_root, &info)?;
    }
    // A first download may not have created the app's private files cache.
    // Resolve its nearest existing directory without following a cache link.
    for parent in destination.ancestors() {
        let Some(info) = cache_directory_metadata(parent)? else {
            continue;
        };
        verify_regular_cache_directory(parent, &info)?;
        let tail = destination
            .strip_prefix(parent)
            .map_err(|_| unverified_mount_path())?;
        if !tail
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(SyncError::Io(
                "Private download cache is not a regular directory.".into(),
            ));
        }
        let prepared = fs::canonicalize(parent)
            .map_err(|e| local_error("inspect private download cache", e))?
            .join(tail);
        if prepared.starts_with(&root) {
            return Err(SyncError::Io(
                "Private download cache cannot be inside the mounted Drive.".into(),
            ));
        }
        return Ok(());
    }
    Err(SyncError::Io(
        "Private download cache path is unavailable.".into(),
    ))
}

fn cache_directory_metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(Some(info)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(local_error("inspect private download cache", e)),
    }
}

fn verify_regular_cache_directory(path: &Path, meta: &fs::Metadata) -> Result<()> {
    if !meta.is_dir() || meta.file_type().is_symlink() || crate::is_reparse_point(path) {
        return Err(SyncError::Io(
            "Private download cache is not a regular directory.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn local_error(step: &str, err: std::io::Error) -> SyncError {
    SyncError::Io(format!("{step}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_cache_cannot_target_a_directory_inside_the_mount() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("mount");
        fs::create_dir(&root).unwrap();
        let nested = root.join("private-cache");
        assert!(verify_cache_outside_mount(&nested.join("files"), &root).is_err());
        assert!(!nested.exists());
    }

    #[cfg(unix)]
    #[test]
    fn shared_cache_cannot_follow_a_link_even_if_the_files_directory_exists() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("mount");
        let outside = dir.path().join("outside");
        let alias = dir.path().join("cache");
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(outside.join("files")).unwrap();
        std::os::unix::fs::symlink(outside, &alias).unwrap();
        assert!(verify_cache_outside_mount(&alias.join("files"), &root).is_err());
    }

    #[test]
    fn shared_cache_requires_a_live_mount_and_an_external_regular_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("mount");
        let cache = temp.path().join("cache");
        let files = cache.join("files");
        let err = verify_cache_outside_mount(&files, &root).unwrap_err();
        assert!(err.to_string().contains("inspect Drive mount"));
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        verify_cache_outside_mount(&files, &root).unwrap();
        assert!(!cache.exists());
        fs::create_dir(&cache).unwrap();
        fs::write(&files, b"local").unwrap();
        let err = verify_cache_outside_mount(&files, &root).unwrap_err();
        assert!(err.to_string().contains("not a regular directory"));
        assert_eq!(fs::read(&files).unwrap(), b"local");
    }

    #[cfg(unix)]
    #[test]
    fn shared_cache_rejects_unresolvable_and_non_directory_ancestors() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("mount");
        fs::create_dir(&root).unwrap();
        let unresolved = temp.path().join("missing/../elsewhere/files");
        assert!(verify_cache_outside_mount(&unresolved, &root).is_err());
        assert!(!temp.path().join("missing").exists());
        fs::write(temp.path().join("blocked"), b"local").unwrap();
        let blocked = temp.path().join("blocked/cache/files");
        let err = verify_cache_outside_mount(&blocked, &root).unwrap_err();
        assert!(err.to_string().contains("inspect private download cache"));
    }

    #[cfg(unix)]
    #[test]
    fn invalid_folder_ids_and_failed_creation_leave_no_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = SyncEngine::new(opendrive_store::Store::open_in_memory().unwrap());
        let account = Uuid::new_v4();
        let root = engine.seed_root_account(account, "Drive").unwrap();
        let dest = ReplicaDestination {
            root: Some(tmp.path()),
            cache: tmp.path(),
            mount: None,
            shared_mount_root: None,
        };
        for id in [0, u64::MAX, root + 100] {
            assert!(matches!(
                dest.prepare_directory(&engine, account, root, id),
                Err(SyncError::NotFound)
            ));
        }
        let mut folder = engine.get_node(root).unwrap().unwrap();
        folder.id = engine.store().lock().reserve_node_id().unwrap();
        folder.drive_id = "folder".into();
        folder.parent_id = Some(root as i64);
        folder.display_name = "a".repeat(4096);
        engine.store().lock().upsert_node(&folder).unwrap();
        let err = dest
            .prepare_directory(&engine, account, root, folder.id as NodeId)
            .unwrap_err();
        assert!(err.to_string().contains("prepare local folder"));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}

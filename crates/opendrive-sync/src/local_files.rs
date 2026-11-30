//! Find regular files in a mounted Drive folder that have no indexed counterpart.

use crate::engine::SyncEngine;
use crate::{is_reparse_point, NodeId};
use opendrive_store::Store;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

type MountedEntry = (String, NodeId, bool, u64);
type MapMountNames = fn(Vec<MountedEntry>) -> Vec<MountedEntry>;

#[derive(Debug, Clone)]
pub struct LocalFile {
    pub name: String,
    pub size: u64,
    pub path: PathBuf,
}

fn mounted_children(
    store: &Store,
    parent: NodeId,
    map_names: MapMountNames,
) -> Option<Vec<MountedEntry>> {
    let children = store.list_children(parent as i64).ok()?;
    Some(map_names(
        children
            .into_iter()
            .map(|node| {
                (
                    node.effective_name().to_owned(),
                    node.id as NodeId,
                    node.is_folder(),
                    node.size as u64,
                )
            })
            .collect(),
    ))
}

fn mounted_folder_parts(
    store: &Store,
    root: NodeId,
    folder: NodeId,
    map_names: MapMountNames,
) -> Option<Vec<String>> {
    let mut current = folder;
    let mut seen = HashSet::new();
    let mut parts = Vec::new();
    while current != root {
        if !seen.insert(current) {
            return None;
        }
        let node = store.get_node(current as i64).ok()??;
        let parent = node.parent_id? as NodeId;
        let (name, _, _, _) = mounted_children(store, parent, map_names)?
            .into_iter()
            .find(|(_, id, is_folder, _)| *id == current && *is_folder)?;
        let mut components = Path::new(&name).components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            return None;
        }
        parts.push(name);
        current = parent;
    }
    Some(parts)
}

fn name_key(name: &str) -> String {
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

impl SyncEngine {
    pub fn unindexed_local_files(
        &self,
        root: NodeId,
        folder: NodeId,
        mount: &Path,
        map_names: MapMountNames,
    ) -> Option<Vec<LocalFile>> {
        let (parts, indexed) = {
            let store = self.store.lock();
            let parts = mounted_folder_parts(&store, root, folder, map_names)?;
            let indexed: HashSet<_> = mounted_children(&store, folder, map_names)?
                .into_iter()
                .map(|(name, _, _, _)| name_key(&name))
                .collect();
            (parts, indexed)
        };
        let folder = parts
            .iter()
            .rev()
            .fold(mount.to_path_buf(), |path, part| path.join(part));
        if !folder
            .canonicalize()
            .ok()?
            .starts_with(mount.canonicalize().ok()?)
        {
            return None;
        }
        let mut files: Vec<_> = fs::read_dir(folder)
            .ok()?
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name().into_string().ok()?;
                let path = entry.path();
                if indexed.contains(&name_key(&name)) || is_reparse_point(&path) {
                    return None;
                }
                let metadata = fs::symlink_metadata(&path).ok()?;
                metadata.is_file().then_some(LocalFile {
                    name,
                    size: metadata.len(),
                    path,
                })
            })
            .collect();
        files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Some(files)
    }
}

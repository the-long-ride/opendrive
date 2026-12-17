//! Windows filename sanitization, deduplication, and CFAPI placeholder reconciliation helpers.

#[cfg(windows)]
use opendrive_sync::NodeId;
pub use opendrive_sync::{deduplicate_windows_names, sanitize_windows_entry_name};
#[cfg(windows)]
use std::path::{Path, PathBuf};

#[cfg(windows)]
fn open_writable_placeholder(path: &Path) -> Option<cloud_filter::placeholder::Placeholder> {
    use cloud_filter::placeholder::Placeholder;
    Placeholder::options()
        .write_access()
        .exclusive()
        .open(path)
        .or_else(|_| Placeholder::options().write_access().open(path))
        .ok()
}

#[cfg(windows)]
pub fn ensure_existing_placeholder(
    path: &Path,
    node_id: NodeId,
    is_dir: bool,
    enable_on_demand: bool,
) {
    use cloud_filter::placeholder::UpdateOptions;
    let Some(mut ph) = open_writable_placeholder(path) else {
        return;
    };
    let blob = node_id.to_le_bytes();
    if let Ok(Some(info)) = ph.info() {
        if info.blob() != blob || !info.is_in_sync() || info.modified_data_size() != 0 {
            return;
        }
        let mut opts = UpdateOptions::default().blob(&blob).mark_in_sync();
        if is_dir && enable_on_demand {
            opts = opts.has_children();
        }
        if let Err(err) = ph.update(opts, None) {
            tracing::warn!(?err, "cfapi placeholder update failed");
        }
    }
}

#[cfg(windows)]
pub(crate) fn cloud_placeholder_node(path: &Path) -> Option<NodeId> {
    use cloud_filter::placeholder::Placeholder;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !opendrive_sync::is_reparse_point(path) {
        return None;
    }
    let info = Placeholder::open(path).ok()?.info().ok()??;
    Some(NodeId::from_le_bytes(info.blob().try_into().ok()?))
}

#[cfg(windows)]
pub fn owns_cloud_directory(path: &Path, node: NodeId, sync_root: bool) -> bool {
    use cloud_filter::placeholder::Placeholder;
    let Ok(ph) = Placeholder::open(path) else {
        return false;
    };
    if sync_root {
        ph.state()
            .ok()
            .flatten()
            .is_some_and(|state| state.sync_root())
    } else {
        ph.info()
            .ok()
            .flatten()
            .is_some_and(|info| info.blob() == node.to_le_bytes())
    }
}

#[cfg(windows)]
pub fn hydrate_matching_file(path: &Path, node: NodeId, size: u64) -> Result<(), String> {
    use cloud_filter::placeholder::{PinOptions, PinState, Placeholder};
    let refused = || {
        "Existing Windows placeholder has a different identity or local changes; it was not replaced.".to_string()
    };
    let mut ph = Placeholder::options()
        .write_access()
        .open(path)
        .map_err(|_| refused())?;
    let initial = ph.info().ok().flatten().ok_or_else(refused)?;
    if initial.blob() != node.to_le_bytes()
        || !initial.is_in_sync()
        || initial.modified_data_size() != 0
        || !std::fs::symlink_metadata(path)
            .is_ok_and(|info| info.len() == size && !info.file_type().is_symlink())
    {
        return Err(refused());
    }
    if size > 0 {
        ph.hydrate(..)
            .map_err(|e| format!("Hydrate Windows placeholder: {e}"))?;
    }
    let hydrated = ph.info().ok().flatten().ok_or_else(refused)?;
    if hydrated.blob() != initial.blob()
        || !hydrated.is_in_sync()
        || hydrated.modified_data_size() != 0
        || hydrated.on_disk_data_size() < size as i64
    {
        return Err(refused());
    }
    ph.mark_pin(PinState::Pinned, PinOptions::default())
        .map_err(|e| format!("Pin Windows placeholder: {e}"))?;
    Ok(())
}

#[cfg(windows)]
pub fn register_created_file(file: &std::fs::File, node: NodeId) {
    use cloud_filter::placeholder::{ConvertOptions, PinOptions, PinState, Placeholder};
    let Ok(owned) = file.try_clone() else {
        return;
    };
    let mut ph = Placeholder::from(owned);
    if ph
        .convert_to_placeholder(
            ConvertOptions::default()
                .blob(node.to_le_bytes().to_vec())
                .mark_in_sync(),
            None,
        )
        .is_ok()
    {
        let _ = ph.mark_pin(PinState::Pinned, PinOptions::default());
    }
}

#[cfg(windows)]
pub fn reconcile_placeholder_dirs(root_path: &Path, rel_dirs: &[PathBuf]) {
    use cloud_filter::placeholder::UpdateOptions;
    let opts = UpdateOptions::default().has_children().mark_in_sync();
    for dir in
        std::iter::once(root_path.to_path_buf()).chain(rel_dirs.iter().map(|r| root_path.join(r)))
    {
        if dir.is_dir() {
            if let Some(mut ph) = open_writable_placeholder(&dir) {
                if matches!(ph.info(), Ok(Some(_))) {
                    if let Err(err) = ph.update(opts.clone(), None) {
                        tracing::warn!(?err, path = %dir.display(), "cfapi placeholder dir update failed");
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn reconcile_placeholder_entries(root_path: &Path, entries: &[(PathBuf, NodeId, bool)]) {
    use cloud_filter::placeholder::UpdateOptions;
    if root_path.is_dir() {
        if let Some(mut ph) = open_writable_placeholder(root_path) {
            if matches!(ph.info(), Ok(Some(_))) {
                if let Err(err) =
                    ph.update(UpdateOptions::default().has_children().mark_in_sync(), None)
                {
                    tracing::warn!(?err, path = %root_path.display(), "cfapi sync root update failed");
                }
            }
        }
    }
    for (rel, node_id, is_dir) in entries {
        let full = root_path.join(rel);
        if full.exists() {
            ensure_existing_placeholder(&full, *node_id, *is_dir, *is_dir);
        } else {
            let sanitized_rel: PathBuf = rel
                .components()
                .map(|c| match c {
                    std::path::Component::Normal(s) => {
                        PathBuf::from(sanitize_windows_entry_name(&s.to_string_lossy()))
                    }
                    other => PathBuf::from(other.as_os_str()),
                })
                .collect();
            let alt = root_path.join(sanitized_rel);
            if alt.exists() {
                ensure_existing_placeholder(&alt, *node_id, *is_dir, *is_dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_and_deduplicate_windows_names_cover_edge_cases() {
        assert_eq!(
            sanitize_windows_entry_name("a/b:c*d?e\"f<g>h|i"),
            "a_b_c_d_e_f_g_h_i"
        );
        assert_eq!(sanitize_windows_entry_name("report.txt . "), "report.txt");
        assert_eq!(sanitize_windows_entry_name("...   "), "unnamed");
        assert_eq!(sanitize_windows_entry_name("con.txt"), "_con.txt");
        assert_eq!(sanitize_windows_entry_name("LPT1"), "_LPT1");
        assert_eq!(sanitize_windows_entry_name("LPT0"), "LPT0");

        let dedup = deduplicate_windows_names(vec![
            ("Notes.txt".into(), 1, false, 10),
            ("notes.txt".into(), 2, false, 20),
            ("Folder".into(), 3, true, 0),
            ("folder".into(), 4, true, 0),
        ]);
        let names: Vec<&str> = dedup.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(
            names,
            ["Notes.txt", "notes (2).txt", "Folder", "folder (2)"]
        );
    }
}

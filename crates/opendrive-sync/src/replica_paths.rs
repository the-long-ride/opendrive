//! Local replica inspection and safe filesystem removal.

use crate::{Result, SyncError};
use opendrive_store::{Node, NodeState};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn replica_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    Some((metadata.len(), metadata.modified().ok()?))
}

pub(crate) fn pick_upload_source(
    node: &Node,
    staged: Option<Vec<u8>>,
    local_replica: Option<&Path>,
    cache_path: Option<&Path>,
) -> Result<Option<Vec<u8>>> {
    if let Some(bytes) = staged {
        return Ok(Some(bytes));
    }
    let disk_path = local_replica
        .filter(|p| p.is_file() && !is_dehydrated_placeholder(p))
        .or_else(|| cache_path.filter(|p| p.is_file() && !is_dehydrated_placeholder(p)));
    let disk_meta = disk_path.and_then(|p| fs::metadata(p).ok());
    let disk_modified_or_unverified = match (disk_path, disk_meta) {
        (Some(_), Some(m)) => {
            let mtime_ms = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            m.len() as i64 != node.size
                || (m.len() > 0
                    && (node.head_revision.is_none()
                        || (node.last_access_ms > 0 && mtime_ms > node.last_access_ms + 1000)))
        }
        _ => false,
    };
    if node.state == NodeState::Dirty || node.drive_id.is_empty() || disk_modified_or_unverified {
        if let Some(p) = disk_path {
            if let Ok(bytes) = fs::read(p) {
                return Ok(Some(bytes));
            }
        }
        if node.drive_id.is_empty() && node.size == 0 {
            return Ok(Some(Vec::new()));
        }
        return Err(SyncError::Other(
            "dirty node has no readable local bytes to sync up".into(),
        ));
    }
    Ok(None)
}

pub(crate) fn remove_regular_non_reparse(path: &Path) {
    if path.is_file() && !is_reparse_point(path) {
        let _ = fs::remove_file(path);
    }
}

fn file_attrs_has_any(path: &Path, mask: u32) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        fs::symlink_metadata(path).is_ok_and(|m| (m.file_attributes() & mask) != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, mask);
        false
    }
}

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

fn is_dehydrated_placeholder(path: &Path) -> bool {
    file_attrs_has_any(
        path,
        FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    )
}

pub fn is_reparse_point(path: &Path) -> bool {
    file_attrs_has_any(path, FILE_ATTRIBUTE_REPARSE_POINT)
}

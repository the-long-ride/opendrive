//! Merge remote metadata, optionally preserving unverified local replicas.

use crate::engine::{sync_err, SyncEngine};
use crate::hydrate::resolve_drive_target;
use crate::path_time::parse_rfc3339_ms;
use crate::{NodeId, Result};
use opendrive_drive::DriveFile;
use opendrive_store::{Node, NodeState, Store};
use uuid::Uuid;

impl SyncEngine {
    pub(crate) fn reconcile_cached_state(
        &self,
        store: &Store,
        existing: Option<&Node>,
        md5: &Option<String>,
        rev: &Option<String>,
    ) -> (NodeState, bool, i64) {
        match existing {
            Some(cur) if cur.state == NodeState::Cached => {
                if cur.md5 == *md5 && cur.head_revision == *rev {
                    (NodeState::Cached, cur.pinned, cur.last_access_ms)
                } else {
                    if let Ok(Some(cp)) = store.get_cache_path(cur.id) {
                        crate::replica_paths::remove_regular_non_reparse(std::path::Path::new(&cp));
                    }
                    let _ = store.remove_cache_entry(cur.id);
                    self.stream_cache.evict_node(cur.id as NodeId);
                    (NodeState::Placeholder, false, 0)
                }
            }
            _ => (NodeState::Placeholder, false, 0),
        }
    }

    pub(crate) fn upsert_hydrated_entry(
        &self,
        store: &Store,
        account_id: Uuid,
        target_parent_id: i64,
        f: DriveFile,
    ) -> Result<String> {
        self.upsert_hydrated_entry_inner(store, account_id, target_parent_id, f, false)
    }

    pub(crate) fn upsert_hydrated_entry_inner(
        &self,
        store: &Store,
        account_id: Uuid,
        target_parent_id: i64,
        f: DriveFile,
        preserve_replicas: bool,
    ) -> Result<String> {
        let (effective_id, effective_mime, kind) = resolve_drive_target(&f);
        let existing = store
            .find_by_drive_id(account_id, &effective_id)
            .ok()
            .flatten();
        if existing
            .as_ref()
            .is_some_and(|ex| matches!(ex.state, NodeState::Dirty | NodeState::Conflict))
        {
            return Ok(effective_id);
        }
        let id = match existing.as_ref() {
            Some(ex) => ex.id,
            None => store.reserve_node_id().map_err(sync_err)?,
        };
        let changed_cached = existing.as_ref().filter(|cur| {
            cur.state == NodeState::Cached
                && (cur.md5 != f.md5 || cur.head_revision != f.head_revision_id)
        });
        let (state, pinned, last_access_ms) =
            if let (true, Some(cur)) = (preserve_replicas, changed_cached) {
                // A fresh remote listing invalidates the cache entry, not the
                // existing disk file. It may have been edited outside OpenDrive.
                store.remove_cache_entry(cur.id).map_err(sync_err)?;
                self.stream_cache.evict_node(cur.id as NodeId);
                (NodeState::Placeholder, false, 0)
            } else {
                self.reconcile_cached_state(store, existing.as_ref(), &f.md5, &f.head_revision_id)
            };
        let modified_ms = f
            .modified_time
            .as_deref()
            .map(parse_rfc3339_ms)
            .unwrap_or(0);
        store
            .upsert_node(&Node {
                id,
                account_id,
                drive_id: effective_id.clone(),
                parent_id: Some(target_parent_id),
                name: f.name.clone(),
                display_name: f.name,
                kind: kind.into(),
                mime: Some(effective_mime),
                size: f.size.unwrap_or(0) as i64,
                md5: f.md5,
                modified_ms,
                head_revision: f.head_revision_id,
                trashed: f.trashed,
                shared_drive_id: None,
                state,
                pinned,
                last_access_ms,
            })
            .map_err(sync_err)?;
        Ok(effective_id)
    }
}

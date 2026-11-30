//! Selection-scoped sync for callers granted access to a single item or subtree.

use crate::engine::{sync_err, SyncEngine};
use crate::replica_ops::SyncSummary;
use crate::{NodeId, Result};
use std::path::Path;
use uuid::Uuid;

impl SyncEngine {
    pub async fn sync_selected_node(
        &self,
        account_id: Uuid,
        root_node: NodeId,
        node_id: NodeId,
        local_account_root: Option<&Path>,
        clear: bool,
    ) -> Result<SyncSummary> {
        let _worker = self.upload_worker.lock().await;
        let targets = self.collect_clear_targets(account_id, node_id)?;
        let mut ids: Vec<_> = targets.files.iter().map(|file| file.id as NodeId).collect();
        ids.sort_unstable();
        let mut file_guards = Vec::with_capacity(ids.len());
        for &id in &ids {
            file_guards.push(self.node_write_lock(id).lock_owned().await);
        }
        let mut uploaded = 0;
        for file in &targets.files {
            let rows = self
                .store
                .lock()
                .pending_content_uploads(file.id)
                .map_err(sync_err)?;
            for row in rows {
                self.process_upload_row(row).await?;
                uploaded += 1;
            }
        }
        let mut targets = self.collect_clear_targets(account_id, node_id)?;
        targets
            .files
            .retain(|file| ids.binary_search(&(file.id as NodeId)).is_ok());
        let (mut summary, verified) = self
            .sync_up_targets_verified(
                account_id,
                root_node,
                targets.files,
                local_account_root,
                clear,
            )
            .await?;
        summary.uploaded_files += uploaded;
        if clear {
            self.clear_verified(summary, verified, targets.folders, false)
        } else {
            Ok(summary)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, VfsEngine};
    use std::ffi::OsStr;

    #[tokio::test]
    async fn staged_write_waits_for_the_selected_nodes_replica_guard() {
        let engine = SyncEngine::new(opendrive_store::Store::open_in_memory().unwrap());
        let root = engine.seed_root_account(Uuid::new_v4(), "Drive").unwrap();
        let file = engine
            .create(root, OsStr::new("file"), Kind::File)
            .await
            .unwrap();
        let lock = engine.node_write_lock(file.id).lock_owned().await;
        let mut write = std::pin::pin!(engine.write(file.id, 0, b"new edit"));
        assert!(tokio::time::timeout(std::time::Duration::ZERO, &mut write)
            .await
            .is_err());
        drop(lock);
        assert_eq!(write.await.unwrap(), 8);
    }
}

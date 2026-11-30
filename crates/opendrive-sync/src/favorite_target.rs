//! Resolve Drive shortcut targets through the regular Explorer node index.

use crate::engine::{sync_err, SyncEngine};
use crate::{Result, SyncError};
use opendrive_drive::{DriveClient, DriveError, DriveFile};
use opendrive_store::{Node, Store};
use std::collections::HashSet;
use uuid::Uuid;

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

impl SyncEngine {
    pub async fn resolve_explorer_drive_node(&self, account: Uuid, drive_id: &str) -> Result<Node> {
        let drive = self.drive_client_for(account)?;
        let remote = drive.file_metadata(drive_id).await;
        let cached = indexed_node(&self.store.lock(), account, drive_id)?;
        match remote {
            Ok(file) if !file.trashed && file.id == drive_id => {
                self.index_favorite_target(account, &drive, file).await
            }
            Ok(_) | Err(DriveError::NotFound) => Err(SyncError::NotFound),
            Err(error @ (DriveError::Http(_) | DriveError::RateLimited)) => {
                cached.ok_or_else(|| sync_err(error))
            }
            Err(error) => Err(sync_err(error)),
        }
    }

    async fn index_favorite_target(
        &self,
        account: Uuid,
        drive: &DriveClient,
        file: DriveFile,
    ) -> Result<Node> {
        let target_id = file.id.clone();
        let real_root = self.ensure_real_root_id(account, drive).await;
        let mut seen = HashSet::from([target_id.clone()]);
        let mut trail = vec![file];
        let (anchor, shared) = loop {
            let child = trail.last().expect("starts with the favorite target");
            let Some(parent) = child.parents.first() else {
                break (None, child.shared_with_me == Some(true));
            };
            if parent == "root" || real_root.as_ref() == Some(parent) {
                break (None, false);
            }
            if !seen.insert(parent.clone()) {
                return Err(SyncError::Other("Invalid Drive folder ancestry".into()));
            }
            let known = indexed_node(&self.store.lock(), account, parent)?;
            if let Some(known) = known.filter(Node::is_folder) {
                break (Some(known.id), false);
            }
            match drive.file_metadata(parent).await {
                Ok(folder)
                    if folder.id == *parent
                        && !folder.trashed
                        && folder.mime_type == FOLDER_MIME =>
                {
                    trail.push(folder);
                }
                Err(DriveError::NotFound | DriveError::Auth) => break (None, true),
                Ok(_) => return Err(SyncError::NotFound),
                Err(err) => return Err(sync_err(err)),
            }
        };
        let store = self.store.lock();
        let mut parent = match anchor {
            Some(id) => id,
            None if shared => self.ensure_shared_with_me_node(&store, account)?,
            None => {
                store
                    .find_by_drive_id(account, "root")
                    .map_err(sync_err)?
                    .ok_or(SyncError::NotFound)?
                    .id
            }
        };
        for item in trail.into_iter().rev() {
            let id = self.upsert_hydrated_entry(&store, account, parent, item)?;
            parent = indexed_node(&store, account, &id)?
                .ok_or(SyncError::NotFound)?
                .id;
        }
        store
            .get_node(parent)
            .map_err(sync_err)?
            .ok_or(SyncError::NotFound)
    }
}

fn indexed_node(store: &Store, account: Uuid, drive_id: &str) -> Result<Option<Node>> {
    Ok(store
        .find_by_drive_id(account, drive_id)
        .map_err(sync_err)?
        .filter(|node| !node.trashed && node.parent_id.is_some()))
}

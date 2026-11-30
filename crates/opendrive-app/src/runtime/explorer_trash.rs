//! Account-scoped Drive Trash bridge.

use super::bridge::Bridge;
use super::bridge_types::str_err;
use super::explorer_helpers::block_on_rt;
use opendrive_drive::{RestoreStatus, TrashPage};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashMutation {
    Restore,
    DeletePermanently,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrashOutcome {
    Restore(RestoreStatus),
    PermanentlyDeleted,
}

impl Bridge {
    pub fn explorer_trash(
        &self,
        account: Uuid,
        parent: Option<&str>,
        page: Option<&str>,
    ) -> Result<TrashPage, String> {
        let (rt, drive) = self.explorer_drive(account)?;
        block_on_rt(rt.handle(), drive.list_trashed(parent, page)).map_err(str_err)
    }

    pub fn change_explorer_trash(
        &self,
        account: Uuid,
        file: &str,
        action: TrashMutation,
    ) -> Result<TrashOutcome, String> {
        self.ensure_writable_account(account)?;
        let (rt, drive) = self.explorer_drive(account)?;
        let lock = self.file_mutation_locks.for_file(file);
        block_on_rt(rt.handle(), async {
            let _guard = lock.lock().await;
            self.ensure_writable_account(account)?;
            match action {
                TrashMutation::Restore => drive
                    .restore_trashed(file)
                    .await
                    .map(TrashOutcome::Restore)
                    .map_err(str_err),
                TrashMutation::DeletePermanently => drive
                    .delete_trashed_permanently(file)
                    .await
                    .map(|()| TrashOutcome::PermanentlyDeleted)
                    .map_err(str_err),
            }
        })
    }
}

//! Bridge access to regular files in the mounted folder.

use super::bridge::Bridge;
use opendrive_sync::{LocalFile, NodeId};
use uuid::Uuid;

impl Bridge {
    pub(crate) fn explorer_unindexed_files(
        &self,
        account_id: Uuid,
        folder_id: NodeId,
    ) -> Option<Vec<LocalFile>> {
        let mount = self.mounts.mounted_account_path(account_id)?;
        let root = self.explorer_root_node(account_id).ok()?;
        #[cfg(windows)]
        let map_names = opendrive_fs_windows::cfapi_placeholders::deduplicate_windows_names;
        #[cfg(not(windows))]
        let map_names = std::convert::identity;
        self.engine
            .unindexed_local_files(root, folder_id, &mount, map_names)
    }
}

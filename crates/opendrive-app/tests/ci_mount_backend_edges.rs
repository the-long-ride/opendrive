//! The null mount backend must validate requests without accessing the OS mount APIs.

use opendrive_app::runtime::mount_manager::{MountBackend, NullMountBackend};
use std::fs;

#[test]
fn default_mount_backend_validates_drive_letters_and_mount_root() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let backend = NullMountBackend;
    let result = backend.set_virtual_drive_with_quota(true, "O", path, None);
    assert_eq!(result.unwrap(), Some('O'));
    let result = backend.set_virtual_drive_with_quota(false, "O", path, None);
    assert_eq!(result.unwrap(), None);
    let result = backend.set_virtual_drive_with_quota(true, "C", path, None);
    assert!(result.is_err());
    backend.sync_this_pc_namespace(true, path, None).unwrap();
    let blocker = path.join("file");
    fs::write(&blocker, b"keep").unwrap();
    let result = backend.sync_this_pc_namespace(true, &blocker, None);
    assert!(result.unwrap_err().contains("not a directory"));
    backend.reconcile_placeholder_entries(path, &[]);
    assert_eq!(fs::read(blocker).unwrap(), b"keep");
}

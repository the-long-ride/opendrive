use super::*;
use opendrive_core::Settings;

#[test]
fn standalone_bridge_excludes_other_users_of_the_same_local_store() {
    let dir = tempfile::tempdir().unwrap();
    let build = |exclusive| {
        build_bridge(
            AppController::new(Settings::default()),
            None,
            Some(dir.path()),
            Arc::new(MemorySecretStore::new()),
            exclusive,
        )
    };
    let standalone = build(true).unwrap();
    let cloned = standalone.clone();
    drop(standalone);
    for exclusive in [false, true] {
        let Err(error) = build(exclusive) else {
            panic!("the existing bridge still owns the local store");
        };
        assert!(error.to_string().contains("OpenDrive local data is in use"));
    }
    drop(cloned);
    assert!(build(false).is_ok());
}

#[test]
fn shared_locks_coexist_but_exclusive_startup_waits_for_every_owner() {
    let dir = tempfile::tempdir().unwrap();
    let first = lock_local_data(dir.path(), false).unwrap();
    let second = lock_local_data(dir.path(), false).unwrap();
    assert!(lock_local_data(dir.path(), true).is_err());
    drop(first);
    assert!(lock_local_data(dir.path(), true).is_err());
    drop(second);
    let exclusive = lock_local_data(dir.path(), true).unwrap();
    assert!(lock_local_data(dir.path(), false).is_err());
    drop(exclusive);
    assert!(lock_local_data(dir.path(), false).is_ok());
}

#[test]
fn bridge_startup_releases_its_lock_when_local_storage_is_unusable() {
    for name in ["runtime.lock", "meta.db", "staging", "stream_cache"] {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join(name);
        if matches!(name, "runtime.lock" | "meta.db") {
            std::fs::create_dir(&blocker).unwrap();
        } else {
            std::fs::write(&blocker, b"not a directory").unwrap();
        }
        let build = || {
            build_bridge(
                AppController::new(Settings::default()),
                None,
                Some(dir.path()),
                Arc::new(MemorySecretStore::new()),
                true,
            )
        };
        assert!(build().is_err(), "{name}");
        if blocker.is_dir() {
            std::fs::remove_dir(&blocker).unwrap();
        } else {
            std::fs::remove_file(&blocker).unwrap();
        }
        assert!(build().is_ok(), "{name}");
    }
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("blocked");
    std::fs::write(&blocker, b"not a directory").unwrap();
    assert!(lock_local_data(&blocker, true).is_err());
}

// The fixture requires a filesystem that accepts arbitrary non-NUL filename bytes.
// macOS filesystems can reject the path before the database validation is reached.
#[cfg(target_os = "linux")]
#[test]
fn bridge_rejects_non_utf8_database_paths_and_releases_the_lock() {
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join(std::ffi::OsString::from_vec(vec![b'x', 0xff]));
    let result = build_bridge(
        AppController::new(Settings::default()),
        None,
        Some(&path),
        Arc::new(MemorySecretStore::new()),
        true,
    );
    assert!(result.is_err());
    assert!(lock_local_data(&path, true).is_ok());
}

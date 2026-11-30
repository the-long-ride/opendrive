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

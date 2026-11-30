use super::*;
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

#[test]
fn uninstall_resolves_only_opendrive_profile_paths() {
    let paths = LocalPaths::current_user().unwrap();
    for root in [&paths.data, &paths.cache, &paths.config] {
        assert!(root.is_absolute());
        assert!(root.ends_with("opendrive"));
    }
    assert!(paths.mount.is_absolute());
    assert!(paths.mount.ends_with("OpenDrive"));
    assert_eq!(paths.temp, std::env::temp_dir());
}

#[test]
fn both_cleanup_choices_can_retry_after_filesystem_errors() {
    let profile = tempfile::tempdir().unwrap();
    let paths = LocalPaths {
        data: profile.path().join("data"),
        cache: profile.path().join("cache"),
        config: profile.path().join("config"),
        mount: profile.path().join("mount"),
        temp: profile.path().join("temp"),
    };
    let common = paths.temp.join("opendrive-cache");
    let fonts = paths.temp.join("opendrive-fonts");
    let state = paths.data.join("meta.db");
    let settings = paths.config.join("credentials.json");
    let run = |mode| perform_cleanup(mode, &paths, &mut || Ok(()), &mut || Ok(()), &mut || Ok(()));

    fs::create_dir_all(&paths.temp).unwrap();
    for root in [&paths.cache, &common, &paths.config] {
        fs::write(root, "keep").unwrap();
        let mode = if root == &paths.config {
            Cleanup::All
        } else {
            Cleanup::Common
        };
        assert!(run(mode)
            .unwrap_err()
            .to_string()
            .contains("is not a folder"));
        assert_eq!(fs::read_to_string(root).unwrap(), "keep");
        fs::remove_file(root).unwrap();
    }

    fs::create_dir(&paths.data).unwrap();
    fs::create_dir(&paths.config).unwrap();
    for file in [fonts, state, settings] {
        fs::write(&file, "fixture").unwrap();
        let handle = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(run(Cleanup::All)
            .unwrap_err()
            .to_string()
            .starts_with("Remove"));
        assert!(file.is_file());
        drop(handle);
        fs::remove_file(file).unwrap();
    }
    run(Cleanup::All).unwrap();
    assert!(!paths.config.exists());
}

#[test]
fn full_cleanup_can_retry_when_settings_or_profile_directories_are_locked() {
    let profile = tempfile::tempdir().unwrap();
    let paths = LocalPaths {
        data: profile.path().join("data"),
        cache: profile.path().join("cache"),
        config: profile.path().join("config"),
        mount: profile.path().join("mount"),
        temp: profile.path().join("temp"),
    };
    fs::create_dir(&paths.config).unwrap();
    fs::create_dir(&paths.mount).unwrap();
    let settings = paths
        .config
        .join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&settings, "saved settings").unwrap();
    let run = || {
        perform_cleanup(
            Cleanup::All,
            &paths,
            &mut || Ok(()),
            &mut || Ok(()),
            &mut || Ok(()),
        )
    };
    let options = || {
        let mut options = fs::OpenOptions::new();
        options.read(true).share_mode(0);
        options
    };
    let settings_lock = options().open(&settings).unwrap();
    assert!(run().unwrap_err().to_string().contains(".settings-"));
    assert!(settings.is_file());
    drop(settings_lock);

    let mount_lock = options()
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(&paths.mount)
        .unwrap();
    assert!(run().unwrap_err().to_string().contains("mount"));
    assert!(!settings.exists());
    assert!(paths.mount.is_dir());
    drop(mount_lock);
    run().unwrap();
    assert!(!paths.mount.exists());
}

#[test]
fn cleanup_reports_invalid_roots_before_detaching_mounts_or_deleting_files() {
    let profile = tempfile::tempdir().unwrap();
    let invalid_root = profile.path().join("a".repeat(32768));
    assert!(cleanup_children(&invalid_root, &["streams"]).is_err());
    assert!(remove_empty_dir(&invalid_root).is_err());
    let paths = LocalPaths {
        data: invalid_root,
        cache: profile.path().join("cache"),
        config: profile.path().join("config"),
        mount: profile.path().join("mount"),
        temp: profile.path().join("temp"),
    };
    assert!(perform_cleanup(
        Cleanup::Common,
        &paths,
        &mut || panic!("invalid profile must not detach"),
        &mut || panic!("invalid profile must not remove credentials"),
        &mut || panic!("invalid profile must not remove environment values"),
    )
    .unwrap_err()
    .to_string()
    .starts_with("Inspect"));
}

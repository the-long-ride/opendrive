use super::*;

#[test]
fn cleanup_choices_keep_user_files_and_separate_caches_from_account_state() {
    let root = tempfile::tempdir().unwrap();
    let shared_install = root.path().join("OpenDrive");
    let config = root.path().join("config");
    let temp = root.path().join("temp");
    let mount = root.path().join("mount");
    let temp_settings = config.join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
    fs::create_dir_all(shared_install.join("stream_cache")).unwrap();
    fs::create_dir_all(shared_install.join("staging")).unwrap();
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&mount).unwrap();
    for file in [
        shared_install.join("stream_cache/cache"),
        shared_install.join("staging/pending"),
        shared_install.join("user.txt"),
        shared_install.join("opendrive.exe"),
        config.join("accounts.json"),
        temp_settings.clone(),
        mount.join("local edit.txt"),
    ] {
        fs::write(file, "fixture").unwrap();
    }
    assert!(choice(&[]).is_err());
    let paths = LocalPaths {
        data: shared_install.clone(),
        cache: shared_install.clone(),
        config: config.clone(),
        mount: mount.clone(),
        temp,
    };
    let removed_integrations = std::cell::Cell::new(0);
    let run = |name: &str| {
        perform_cleanup(
            choice(&[name.into()]).unwrap(),
            &paths,
            &mut || Ok(()),
            &mut || {
                removed_integrations.set(removed_integrations.get() + 1);
                Ok(())
            },
            &mut || Ok(()),
        )
        .unwrap()
    };
    run("none");
    assert!(!shared_install.join("runtime.lock").exists());
    let active = ui::lock_local_data(&shared_install, false).unwrap();
    assert!(perform_cleanup(
        Cleanup::All,
        &paths,
        &mut || panic!("must not detach a live mount"),
        &mut || Ok(()),
        &mut || Ok(())
    )
    .is_err());
    drop(active);
    run("none");
    assert!(shared_install.join("stream_cache/cache").is_file());
    run("common");
    assert!(!shared_install.join("stream_cache").exists());
    assert!(shared_install.join("staging/pending").is_file());
    assert!(config.join("accounts.json").is_file());
    assert_eq!(removed_integrations.get(), 0);
    run("all");
    run("all");
    assert!(!shared_install.join("staging").exists());
    assert!(!config.join("accounts.json").exists());
    assert!(!temp_settings.exists());
    assert!(!shared_install.join("runtime.lock").exists());
    assert!(mount.join("local edit.txt").is_file());
    assert_eq!(removed_integrations.get(), 2);
    assert!(shared_install.join("opendrive.exe").is_file());
    remove_empty_dir(&shared_install).unwrap();
    remove_empty_dir(&config).unwrap();
    assert!(!config.exists());
    assert_eq!(
        fs::read_to_string(shared_install.join("user.txt")).unwrap(),
        "fixture"
    );
}

#[test]
fn cleanup_recovers_after_profile_operations_fail_and_never_creates_missing_roots() {
    let temp = tempfile::tempdir().unwrap();
    let paths = LocalPaths {
        data: temp.path().join("data"),
        cache: temp.path().join("cache"),
        config: temp.path().join("config"),
        mount: temp.path().join("mount"),
        temp: temp.path().join("temp"),
    };
    assert!(run(vec!["invalid".into()]).is_err());
    assert!(choice(&["all".into(), "common".into()]).is_err());
    assert_eq!(
        configured_letter(&paths.config),
        opendrive_core::Settings::default().virtual_drive_letter
    );
    perform_cleanup(
        Cleanup::Common,
        &paths,
        &mut || Ok(()),
        &mut || panic!("credentials"),
        &mut || panic!("environment"),
    )
    .unwrap();
    assert!(!paths.data.exists());

    fs::create_dir_all(&paths.data).unwrap();
    fs::create_dir_all(&paths.config).unwrap();
    let settings = opendrive_core::Settings {
        virtual_drive_letter: "Q".into(),
        ..Default::default()
    };
    opendrive_core::save_settings(&paths.config, &settings).unwrap();
    assert_eq!(configured_letter(&paths.config), "Q");
    assert!(detach_mounts(&paths, true, |_, _| panic!("active mount")).is_err());
    detach_mounts(&paths, false, |path, letter| {
        assert_eq!(letter, "Q");
        assert!(path.ends_with("mount"));
    })
    .unwrap();
    let database = paths.data.join("meta.db");
    fs::write(&database, "fixture").unwrap();
    for failed_step in 0..3 {
        assert!(perform_cleanup(
            Cleanup::All,
            &paths,
            &mut || if failed_step == 0 {
                bail!("mount busy")
            } else {
                Ok(())
            },
            &mut || if failed_step == 1 {
                bail!("credentials unavailable")
            } else {
                assert!(failed_step > 0);
                Ok(())
            },
            &mut || {
                assert_eq!(failed_step, 2);
                bail!("registry unavailable")
            },
        )
        .is_err());
        assert!(database.is_file());
    }
    perform_cleanup(
        Cleanup::All,
        &paths,
        &mut || Ok(()),
        &mut || Ok(()),
        &mut || Ok(()),
    )
    .unwrap();
    assert!(!paths.data.exists());
    assert!(!paths.config.exists());
}

#[test]
fn cleanup_rejects_a_non_directory_root_and_preserves_unrecognized_temp_files() {
    let temp = tempfile::tempdir().unwrap();
    let root_file = temp.path().join("not-a-directory");
    fs::write(&root_file, "keep").unwrap();
    assert!(cleanup_children(&root_file, &["streams"]).is_err());
    assert_eq!(fs::read_to_string(root_file).unwrap(), "keep");
    let config = temp.path().join("profile");
    fs::create_dir(&config).unwrap();
    for name in ["accounts.json", "notes.txt", ".settings-custom.tmp"] {
        fs::write(config.join(name), "keep").unwrap();
    }
    cleanup_files(
        Cleanup::All,
        &temp.path().join("data"),
        &temp.path().join("cache"),
        &config,
        temp.path(),
    )
    .unwrap();
    assert!(!config.join("accounts.json").exists());
    assert!(config.join("notes.txt").is_file());
    assert!(config.join(".settings-custom.tmp").is_file());
}

#[test]
fn cleanup_refuses_reparse_points_and_handles_a_retry_after_delete_failure() {
    use std::os::windows::fs::OpenOptionsExt;

    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let outside = temp.path().join("outside");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&outside).unwrap();
    let protected = outside.join("keep.txt");
    fs::write(&protected, "keep").unwrap();
    let cached = profile.join("stream_cache");
    let junction = std::process::Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(&cached)
        .arg(&outside)
        .output()
        .unwrap();
    assert!(
        junction.status.success(),
        "{}",
        String::from_utf8_lossy(&junction.stderr)
    );
    assert!(cleanup_children(&profile, &["stream_cache"])
        .unwrap_err()
        .to_string()
        .contains("reparse point"));
    assert_eq!(fs::read_to_string(&protected).unwrap(), "keep");
    fs::remove_dir(&cached).unwrap();
    let database = profile.join("meta.db");
    fs::write(&database, "fixture").unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&database)
        .unwrap();
    assert!(cleanup_owned(&database)
        .unwrap_err()
        .to_string()
        .contains("Remove"));
    drop(handle);
    cleanup_owned(&database).unwrap();
    assert!(!database.exists());
}

#[test]
fn cleanup_reports_windows_path_and_directory_errors_before_retrying() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    let temp = tempfile::tempdir().unwrap();
    let oversized = temp.path().join("a".repeat(32768));
    assert!(metadata(&oversized)
        .unwrap_err()
        .to_string()
        .starts_with("Inspect"));

    let empty = temp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(&empty)
        .unwrap();
    assert!(remove_empty_dir(&empty)
        .unwrap_err()
        .to_string()
        .starts_with("Remove"));
    drop(handle);
    remove_empty_dir(&empty).unwrap();
    assert!(!empty.exists());
}

#[test]
fn full_cleanup_removes_both_agent_integrations_before_credentials() {
    let expected = ["uninstall-mcp", "uninstall-skill"];
    for (failure_at, call_count, message) in [
        (Some(expected[0]), 1, "agent cleanup failed"),
        (Some(expected[1]), 2, "agent cleanup failed"),
        (None, 2, "keychain: credential store unavailable"),
    ] {
        let mut calls = Vec::new();
        let result = remove_integrations_and_credentials(
            &mut |args| {
                assert_eq!(&args[1..], ["all"]);
                calls.push(args[0].clone());
                ensure!(failure_at != Some(args[0].as_str()), "agent cleanup failed");
                Ok(())
            },
            || {
                Err(opendrive_auth::AuthError::Keychain(
                    "credential store unavailable".into(),
                ))
            },
        );
        assert_eq!(result.unwrap_err().to_string(), message);
        assert_eq!(calls, expected[..call_count]);
    }
}

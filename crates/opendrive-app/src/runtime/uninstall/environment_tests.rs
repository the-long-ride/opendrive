use super::super::{perform_cleanup, Cleanup, LocalPaths};
use super::*;
use std::cell::Cell;
use std::fs;
use std::process::Command;
use windows_sys::Win32::System::Registry::KEY_QUERY_VALUE;

struct IsolatedRegistry(String);

impl IsolatedRegistry {
    fn new() -> Self {
        Self(format!(
            r"Software\OpenDriveUninstallTest-{}",
            uuid::Uuid::new_v4()
        ))
    }

    fn command(&self, operation: &str, args: &[&str]) -> std::process::Output {
        Command::new("reg.exe")
            .args([operation, &format!(r"HKCU\{}", self.0)])
            .args(args)
            .output()
            .unwrap()
    }

    fn exists(&self, name: &str) -> bool {
        self.command("query", &["/v", name]).status.success()
    }
}

impl Drop for IsolatedRegistry {
    fn drop(&mut self) {
        let _ = self.command("delete", &["/f"]);
    }
}

#[test]
fn removes_only_opendrive_values_from_an_isolated_windows_registry_key() {
    let registry = IsolatedRegistry::new();
    let managed = [
        "OPENDRIVE_CLIENT_ID",
        "OPENDRIVE_CLIENT_SECRET",
        "OPENDRIVE_MCP_TOKEN",
        "OPENDRIVE_DISABLE_WATCHDOG",
    ];
    let unrelated = ["OPENDRIVE_CUSTOM_TOOL", "PATH"];
    for name in managed.into_iter().chain(unrelated) {
        assert!(registry
            .command("add", &["/v", name, "/t", "REG_SZ", "/d", "fixture", "/f"])
            .status
            .success());
        assert!(registry.exists(name));
    }
    let profile = tempfile::tempdir().unwrap();
    let paths = LocalPaths {
        data: profile.path().join("data"),
        cache: profile.path().join("cache"),
        config: profile.path().join("config"),
        mount: profile.path().join("mount"),
        temp: profile.path().join("temp"),
    };
    let common_files = [
        paths.data.join("stream_cache/segment"),
        paths.cache.join("avatars/avatar.png"),
        paths.temp.join("opendrive-cache/streams/chunk"),
    ];
    let full_files = [
        paths.data.join("meta.db"),
        paths.temp.join("opendrive-fonts/preview"),
        paths.config.join("credentials.json"),
    ];
    let user_file = paths.mount.join("local file.txt");
    for file in common_files.iter().chain(&full_files).chain([&user_file]) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "fixture").unwrap();
    }
    let credentials_present = Cell::new(true);
    let run = |mode| {
        perform_cleanup(
            mode,
            &paths,
            &mut || Ok(()),
            &mut || {
                credentials_present.set(false);
                Ok(())
            },
            &mut || delete_user_values(HKEY_CURRENT_USER, &registry.0),
        )
        .unwrap()
    };
    run(Cleanup::Common);
    assert!(credentials_present.get());
    assert!(common_files.iter().all(|file| !file.exists()));
    assert!(full_files.iter().all(|file| file.is_file()));
    assert!(user_file.is_file());
    for name in managed {
        assert!(registry.exists(name));
    }
    run(Cleanup::All);
    run(Cleanup::All);
    assert!(!credentials_present.get());
    assert!(full_files.iter().all(|file| !file.exists()));
    assert!(user_file.is_file());
    for name in managed {
        assert!(!registry.exists(name));
    }
    for name in unrelated {
        assert!(registry.exists(name));
    }
    assert!(registry.command("delete", &["/f"]).status.success());
    delete_user_values(HKEY_CURRENT_USER, &registry.0).unwrap();
}

#[test]
fn reports_registry_access_failures_and_leaves_values_available_for_retry() {
    let registry = IsolatedRegistry::new();
    let name = "OPENDRIVE_CLIENT_ID";
    assert!(registry
        .command("add", &["/v", name, "/d", "fixture", "/f"])
        .status
        .success());
    assert!(delete_user_values(null_mut(), &registry.0)
        .unwrap_err()
        .to_string()
        .contains("Open current-user registry"));
    let read_only_key = open_key(HKEY_CURRENT_USER, &registry.0, KEY_QUERY_VALUE)
        .unwrap()
        .unwrap();
    let error = remove_values(&read_only_key).unwrap_err();
    assert!(error.to_string().contains(name));
    assert!(registry.exists(name));
    drop(read_only_key);
    delete_user_values(HKEY_CURRENT_USER, &registry.0).unwrap();
    assert!(!registry.exists(name));
}

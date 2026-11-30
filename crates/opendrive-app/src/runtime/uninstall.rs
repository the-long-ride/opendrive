//! Receives the Windows uninstaller's explicit local cleanup choice.

mod environment;

use crate::runtime::{agents, mount_manager, ui};
use anyhow::{bail, ensure, Context, Result};
use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

const REPARSE_POINT: u32 = 0x400;
const CACHE: &[&str] = &["streams", "stream_cache", "avatars"];
const STATE: &[&str] = &[
    "staging",
    "files",
    "fonts",
    "meta.db",
    "meta.db-shm",
    "meta.db-wal",
    "meta.db-journal",
    "opendrive.ico",
    "opendrive.lock",
    "mount-owner.pid",
];
const CONFIG: &[&str] = &["settings.json", "accounts.json", "credentials.json"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cleanup {
    None,
    Common,
    All,
}

fn choice(args: &[String]) -> Result<Cleanup> {
    if let [mode] = args {
        match mode.as_str() {
            "none" => return Ok(Cleanup::None),
            "common" => return Ok(Cleanup::Common),
            "all" => return Ok(Cleanup::All),
            _ => {}
        }
    }
    bail!("Expected exactly one Windows uninstall cleanup choice")
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.file_attributes() & REPARSE_POINT == 0,
                "OpenDrive path is a reparse point: {}",
                path.display()
            );
            Ok(Some(meta))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Inspect {}", path.display())),
    }
}

fn cleanup_owned(path: &Path) -> Result<()> {
    let Some(meta) = metadata(path)? else {
        return Ok(());
    };
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
    .with_context(|| format!("Remove {}", path.display()))
}

fn cleanup_children(root: &Path, names: &[&str]) -> Result<()> {
    let Some(meta) = metadata(root)? else {
        return Ok(());
    };
    ensure!(
        meta.is_dir(),
        "OpenDrive path is not a folder: {}",
        root.display()
    );
    for name in names {
        cleanup_owned(&root.join(name))?;
    }
    Ok(())
}

fn remove_empty_dir(path: &Path) -> Result<()> {
    if metadata(path)?.is_some_and(|meta| meta.is_dir()) {
        match fs::remove_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {}
            Err(error) => return Err(error).with_context(|| format!("Remove {}", path.display())),
        }
    }
    Ok(())
}

fn cleanup_files(
    mode: Cleanup,
    data: &Path,
    cache: &Path,
    config: &Path,
    temp: &Path,
) -> Result<()> {
    if mode == Cleanup::None {
        return Ok(());
    }
    for root in [data, cache] {
        cleanup_children(root, CACHE)?;
    }
    cleanup_children(&temp.join("opendrive-cache"), &["streams"])?;
    if mode == Cleanup::All {
        cleanup_owned(&temp.join("opendrive-fonts"))?;
        cleanup_children(data, STATE)?;
        cleanup_children(config, CONFIG)?;
        if metadata(config)?.is_some() {
            for entry in fs::read_dir(config)? {
                let entry = entry?;
                let name = entry.file_name();
                let owned = name
                    .to_str()
                    .and_then(|name| name.strip_prefix(".settings-")?.strip_suffix(".tmp"))
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
                if owned {
                    cleanup_owned(&entry.path())?;
                }
            }
        }
    }
    Ok(())
}

struct LocalPaths {
    data: PathBuf,
    cache: PathBuf,
    config: PathBuf,
    mount: PathBuf,
    temp: PathBuf,
}

impl LocalPaths {
    fn current_user() -> Result<Self> {
        Ok(Self {
            data: opendrive_platform::data_dir()?,
            cache: opendrive_platform::cache_dir()?,
            config: opendrive_platform::config_dir()?,
            mount: opendrive_platform::mount_root()?,
            temp: std::env::temp_dir(),
        })
    }
}

fn perform_cleanup(
    mode: Cleanup,
    paths: &LocalPaths,
    detach: &mut dyn FnMut() -> Result<()>,
    remove_integrations_and_credentials: &mut dyn FnMut() -> Result<()>,
    remove_environment: &mut dyn FnMut() -> Result<()>,
) -> Result<()> {
    let lock_path = paths.data.join("runtime.lock");
    let lock = if metadata(&paths.data)?.is_some() && metadata(&lock_path)?.is_some() {
        Some(ui::lock_local_data(&paths.data, true)?)
    } else {
        None
    };
    detach()?;
    if mode == Cleanup::All {
        remove_integrations_and_credentials()?;
        remove_environment()?;
    }
    cleanup_files(mode, &paths.data, &paths.cache, &paths.config, &paths.temp)?;
    drop(lock);
    if mode == Cleanup::All {
        cleanup_owned(&lock_path)?;
        for directory in [
            &paths.data,
            &paths.cache,
            &paths.config,
            &paths.mount,
            &paths.temp.join("opendrive-cache"),
        ] {
            remove_empty_dir(directory)?;
        }
    }
    Ok(())
}

fn detach_mounts(paths: &LocalPaths, busy: bool, cleanup: fn(&Path, &str)) -> Result<()> {
    ensure!(!busy, "Close the running OpenDrive process first");
    cleanup(&paths.mount, &configured_letter(&paths.config));
    Ok(())
}

fn configured_letter(config: &Path) -> String {
    opendrive_core::load_settings(config)
        .unwrap_or_default()
        .virtual_drive_letter
}

fn remove_integrations_and_credentials(
    run_agent_command: &mut dyn FnMut(Vec<String>) -> Result<()>,
    remove_credentials: fn() -> opendrive_auth::Result<()>,
) -> Result<()> {
    for action in ["uninstall-mcp", "uninstall-skill"] {
        run_agent_command(vec![action.into(), "all".into()])?;
    }
    Ok(remove_credentials()?)
}

pub fn run(args: Vec<String>) -> Result<()> {
    let mode = choice(&args)?;
    let paths = LocalPaths::current_user()?;
    perform_cleanup(
        mode,
        &paths,
        &mut || {
            detach_mounts(
                &paths,
                mount_manager::live::is_foreign_mount_owner_alive(),
                mount_manager::cleanup_os_mounts,
            )
        },
        &mut || {
            remove_integrations_and_credentials(
                &mut agents::run_command,
                opendrive_auth::remove_opendrive_credentials,
            )
        },
        &mut environment::remove_current_user_values,
    )
}

#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod tests;

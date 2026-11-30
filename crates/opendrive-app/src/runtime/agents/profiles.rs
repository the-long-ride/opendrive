use super::{config, read, SKILL};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn paths(root: &Path) -> (PathBuf, PathBuf) {
    (
        root.join("mcp_config.json"),
        root.join("skills/opendrive/SKILL.md"),
    )
}

pub(super) fn devin_paths(home: &Path) -> (PathBuf, PathBuf) {
    let current = if cfg!(windows) {
        std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
            .join("Devin")
    } else {
        home.join(".config/devin")
    };
    paths(&current)
}

fn legacy_paths(home: &Path) -> (PathBuf, PathBuf) {
    paths(&home.join(".codeium/windsurf"))
}

pub(super) fn devin_installed(home: &Path, config_path: &Path) -> Result<bool> {
    let legacy = legacy_paths(home).0;
    Ok(config::installed(config_path)? || legacy != config_path && config::installed(&legacy)?)
}

pub(super) fn remove_devin_mcp(home: &Path, config_path: &Path) -> Result<()> {
    let current = config::edit(config_path, None);
    let legacy = legacy_paths(home).0;
    let legacy = config::installed(&legacy).and_then(|managed| {
        if managed {
            config::edit(&legacy, None)
        } else {
            Ok(())
        }
    });
    current.and(legacy)
}

pub(super) fn skill_installed(path: &Path) -> Result<bool> {
    Ok(read(path)?.is_some_and(|content| content == SKILL))
}

pub(super) fn devin_skill_installed(home: &Path, path: &Path) -> Result<bool> {
    let legacy = legacy_paths(home).1;
    Ok(skill_installed(path)? || legacy != path && skill_installed(&legacy)?)
}

pub(super) fn remove_devin_skill(home: &Path, path: &Path) -> Result<()> {
    let current = edit_skill(path, false);
    let legacy = legacy_paths(home).1;
    let legacy = skill_installed(&legacy).and_then(|managed| {
        if managed {
            edit_skill(&legacy, false)
        } else {
            Ok(())
        }
    });
    current.and(legacy)
}

pub(super) fn edit_skill(skill: &Path, install: bool) -> Result<()> {
    let existing = read(skill)?;
    ensure!(
        existing.as_deref().is_none_or(|data| data == SKILL),
        "A custom OpenDrive skill already exists at {}",
        skill.display()
    );
    if install && existing.is_none() {
        config::write(skill, SKILL, None)?;
    } else if !install && existing.is_some() {
        fs::remove_file(skill).with_context(|| format!("Remove {}", skill.display()))?;
        if let Some(dir) = skill.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "profiles_tests.rs"]
mod tests;

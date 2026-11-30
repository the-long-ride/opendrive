//! Atomic edits of the OpenDrive entry in an agent's user config.

pub(super) mod opencode;

use super::{read, NAME};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::Path;
use toml_edit::{Array, DocumentMut, Item, Table};
use uuid::Uuid;

const TOML_SERVERS: &str = "mcp_servers";
const JSON_SERVERS: &str = "mcpServers";

fn is_toml(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "toml")
}

fn owned<'a>(
    exe: &str,
    command: Option<&str>,
    args: Option<impl IntoIterator<Item = Option<&'a str>>>,
) -> bool {
    let Some(command) = command else { return false };
    let Some(args) = args else { return false };
    if !(command == exe || cfg!(windows) && command.eq_ignore_ascii_case(exe)) {
        return false;
    }
    let mut args = args.into_iter();
    args.next().flatten() == Some("mcp")
        && args.next().flatten() == Some("--account")
        && args
            .next()
            .flatten()
            .is_some_and(|arg| arg.parse::<Uuid>().is_ok())
        && args.next().is_none()
}

fn toml_owned(entry: &Item, exe: &str) -> bool {
    let Some(entry) = entry.as_table_like() else {
        return false;
    };
    entry.iter().count() == 2
        && owned(
            exe,
            entry.get("command").and_then(Item::as_str),
            entry
                .get("args")
                .and_then(Item::as_array)
                .map(|args| args.iter().map(toml_edit::Value::as_str)),
        )
}

fn json_owned(entry: &Value, exe: &str) -> bool {
    let Some(object) = entry.as_object() else {
        return false;
    };
    let standard = object.len() == 2
        || object.len() == 3 && entry.get("type").and_then(Value::as_str) == Some("stdio");
    standard
        && owned(
            exe,
            entry.get("command").and_then(Value::as_str),
            entry
                .get("args")
                .and_then(Value::as_array)
                .map(|args| args.iter().map(Value::as_str)),
        )
}

pub(super) fn installed(path: &Path) -> Result<bool> {
    let Some(raw) = read(path)? else {
        return Ok(false);
    };
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("OpenDrive path is not valid UTF-8")?;
    let raw = raw.trim_start_matches('\u{feff}');
    if is_toml(path) {
        let doc = raw
            .parse::<DocumentMut>()
            .context("Invalid TOML configuration")?;
        let Some(servers) = doc.get(TOML_SERVERS) else {
            return Ok(false);
        };
        let servers = servers
            .as_table_like()
            .context("mcp_servers must be a table")?;
        Ok(servers
            .get(NAME)
            .is_some_and(|entry| toml_owned(entry, exe)))
    } else {
        let doc: Value = serde_json::from_str(raw).context("Invalid JSON configuration")?;
        let doc = doc
            .as_object()
            .context("Agent configuration must be a JSON object")?;
        let Some(servers) = doc.get(JSON_SERVERS) else {
            return Ok(false);
        };
        let servers = servers
            .as_object()
            .context("mcpServers must be a JSON object")?;
        Ok(servers
            .get(NAME)
            .is_some_and(|entry| json_owned(entry, exe)))
    }
}

fn edit_toml(raw: &str, exe: &str, install: Option<Uuid>) -> Result<Option<String>> {
    let mut doc = raw
        .parse::<DocumentMut>()
        .context("Invalid TOML configuration")?;
    if doc.get(TOML_SERVERS).is_none() {
        if install.is_none() {
            return Ok(None);
        }
        let mut root = Table::new();
        root.set_implicit(true);
        doc.insert(TOML_SERVERS, Item::Table(root));
    }
    let servers = doc[TOML_SERVERS]
        .as_table_like_mut()
        .context("mcp_servers must be a table")?;
    if let Some(existing) = servers.get(NAME) {
        ensure!(
            toml_owned(existing, exe),
            "An existing OpenDrive MCP entry uses custom settings"
        );
    } else if install.is_none() {
        return Ok(None);
    }
    if let Some(account) = install {
        let mut entry = Table::new();
        entry.insert("command", toml_edit::value(exe));
        let args: Array = ["mcp", "--account", &account.to_string()]
            .into_iter()
            .collect();
        entry.insert("args", toml_edit::value(args));
        servers.insert(NAME, Item::Table(entry));
    } else {
        servers.remove(NAME);
    }
    Ok(Some(doc.to_string()))
}

fn edit_json(raw: &str, exe: &str, install: Option<Uuid>) -> Result<Option<String>> {
    let mut doc: Value = serde_json::from_str(raw).context("Invalid JSON configuration")?;
    let doc = doc
        .as_object_mut()
        .context("Agent configuration must be a JSON object")?;
    if !doc.contains_key(JSON_SERVERS) && install.is_none() {
        return Ok(None);
    }
    let servers = doc
        .entry(JSON_SERVERS)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("mcpServers must be a JSON object")?;
    if let Some(existing) = servers.get(NAME) {
        ensure!(
            json_owned(existing, exe),
            "An existing OpenDrive MCP entry uses custom settings"
        );
    } else if install.is_none() {
        return Ok(None);
    }
    if let Some(account) = install {
        servers.insert(
            NAME.into(),
            json!({
                "command": exe, "args": ["mcp", "--account", account.to_string()],
            }),
        );
    } else {
        servers.remove(NAME);
    }
    Ok(Some(format!("{}\n", serde_json::to_string_pretty(doc)?)))
}

pub(super) fn edit(path: &Path, account: Option<Uuid>) -> Result<()> {
    let previous = read(path)?;
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("OpenDrive path is not valid UTF-8")?;
    let changed = if is_toml(path) {
        edit_toml(
            previous
                .as_deref()
                .unwrap_or_default()
                .trim_start_matches('\u{feff}'),
            exe,
            account,
        )?
    } else {
        edit_json(
            previous
                .as_deref()
                .unwrap_or("{}")
                .trim_start_matches('\u{feff}'),
            exe,
            account,
        )?
    };
    if let Some(changed) = changed.filter(|next| Some(next) != previous.as_ref()) {
        write(path, &changed, previous.as_deref())?;
    }
    Ok(())
}

pub(super) fn write(path: &Path, content: &str, previous: Option<&str>) -> Result<()> {
    let target = if previous.is_some() {
        path.canonicalize()?
    } else {
        path.to_path_buf()
    };
    let parent = target
        .parent()
        .context("Agent configuration has no parent folder")?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(content.as_bytes())?;
    if previous.is_some() {
        temporary
            .as_file()
            .set_permissions(fs::metadata(&target)?.permissions())?;
        ensure!(
            read(&target)?.as_deref() == previous,
            "Agent configuration changed while it was being edited"
        );
        temporary.persist(&target).map_err(|error| error.error)?;
    } else {
        temporary
            .persist_noclobber(&target)
            .map_err(|error| error.error)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

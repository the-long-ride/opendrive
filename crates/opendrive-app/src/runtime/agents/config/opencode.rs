use super::{owned, read, write, NAME};
use anyhow::{ensure, Context, Result};
use jsonc_parser::{
    cst::{CstInputValue, CstObject, CstRootNode},
    parse_to_serde_value, ParseOptions,
};
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

fn servers(root: &CstObject, create: bool) -> Result<Option<CstObject>> {
    if root.get("mcp").is_none() && !create {
        return Ok(None);
    }
    let mcp = root
        .object_value_or_create("mcp")
        .context("OpenCode mcp must be an object")?;
    let has_v1_server = || {
        mcp.properties().iter().any(|property| {
            let Some(value) = property.value() else {
                return false;
            };
            let Ok(entry) =
                parse_to_serde_value::<Value>(&value.to_string(), &ParseOptions::default())
            else {
                return false;
            };
            matches!(entry["type"].as_str(), Some("local" | "remote"))
                || entry.get("enabled").is_some_and(Value::is_boolean)
        })
    };
    if mcp.get("servers").is_none() && has_v1_server() {
        // OpenCode V1 stores server names directly under mcp.
        return Ok(Some(mcp));
    }
    if mcp.get("servers").is_none() && !create {
        return Ok(None);
    }
    Ok(Some(
        mcp.object_value_or_create("servers")
            .context("OpenCode mcp.servers must be an object")?,
    ))
}

fn is_managed(entry: &str, exe: &str) -> Result<bool> {
    let entry = parse_to_serde_value::<Value>(entry, &ParseOptions::default())?;
    let command = entry["command"].as_array();
    Ok(entry.as_object().is_some_and(|object| object.len() == 2)
        && entry["type"].as_str() == Some("local")
        && owned(
            exe,
            command
                .and_then(|args| args.first())
                .and_then(Value::as_str),
            command.map(|args| args.iter().skip(1).map(Value::as_str)),
        ))
}

pub(in crate::runtime::agents) fn installed(path: &Path) -> Result<bool> {
    let Some(raw) = read(path)? else {
        return Ok(false);
    };
    let root = CstRootNode::parse(raw.trim_start_matches('\u{feff}'), &ParseOptions::default())?;
    let root = root
        .object_value()
        .context("OpenCode configuration must be an object")?;
    let Some(entry) = servers(&root, false)?.and_then(|servers| servers.get(NAME)) else {
        return Ok(false);
    };
    let exe = std::env::current_exe()?;
    is_managed(
        &entry
            .value()
            .context("OpenCode MCP entry has no value")?
            .to_string(),
        exe.to_str().context("OpenDrive path is not valid UTF-8")?,
    )
}

pub(in crate::runtime::agents) fn edit(path: &Path, account: Option<Uuid>) -> Result<()> {
    let previous = read(path)?;
    let raw = previous.as_deref().unwrap_or("{}\n");
    let root = CstRootNode::parse(raw.trim_start_matches('\u{feff}'), &ParseOptions::default())?;
    let object = root
        .object_value()
        .context("OpenCode configuration must be an object")?;
    let Some(servers) = servers(&object, account.is_some())? else {
        return Ok(());
    };
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("OpenDrive path is not valid UTF-8")?;
    let existing = servers.get(NAME);
    if let Some(entry) = &existing {
        ensure!(
            is_managed(
                &entry
                    .value()
                    .context("OpenCode MCP entry has no value")?
                    .to_string(),
                exe
            )?,
            "An existing OpenDrive MCP entry uses custom settings"
        );
    }
    match (existing, account) {
        (Some(entry), None) => entry.remove(),
        (None, None) => return Ok(()),
        (entry, Some(account)) => {
            let command = [exe, "mcp", "--account", &account.to_string()]
                .into_iter()
                .map(CstInputValue::from)
                .collect::<Vec<_>>();
            let value = CstInputValue::Object(vec![
                ("type".into(), "local".into()),
                ("command".into(), CstInputValue::Array(command)),
            ]);
            if let Some(entry) = entry {
                entry.set_value(value);
            } else {
                servers.append(NAME, value);
            }
        }
    }
    let rendered = root.to_string();
    let rendered = if raw.starts_with('\u{feff}') {
        format!("\u{feff}{rendered}")
    } else {
        rendered
    };
    write(path, &rendered, previous.as_deref())
}

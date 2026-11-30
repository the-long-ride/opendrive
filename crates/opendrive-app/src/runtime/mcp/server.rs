//! MCP tool definitions and execution through the account-bound Explorer bridge.

use super::listing::FolderPages;
use super::SessionGrant;
use crate::runtime::bridge::Bridge;
use opendrive_sync::NodeId;
use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, JsonObject,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::{RequestContext, RoleServer},
    ErrorData, ServerHandler,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::Semaphore;

#[cfg(test)]
#[path = "capacity_tests.rs"]
mod capacity_tests;

#[derive(Clone)]
pub(super) struct ExplorerServer {
    pub(super) bridge: Bridge,
    grant: SessionGrant,
    operations: Arc<Semaphore>,
    require_mount: bool,
    pub(super) pages: Arc<std::sync::Mutex<FolderPages>>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Arguments {
    pub folder: Option<NodeId>,
    pub node: Option<NodeId>,
    pub destination: Option<NodeId>,
    pub name: Option<String>,
    pub shared: Option<bool>,
    pub offset: Option<usize>,
    pub cursor: Option<String>,
    pub parent: Option<String>,
    pub favorite: Option<i64>,
}

type ToolSpec = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

const READ_TOOLS: &[ToolSpec] = &[
    (
        "diagnostics",
        "Show aggregate queue, error, and cache counts with credentials and paths omitted",
        &[],
        &[],
    ),
    (
        "list_folder",
        "List at most 100 entries in a Drive folder, or a My Drive or Shared with me root",
        &[],
        &["folder", "shared", "cursor"],
    ),
    (
        "list_favorites",
        "List at most 100 entries in the account's virtual Favorites tree",
        &[],
        &["favorite", "offset"],
    ),
    (
        "list_trash",
        "Browse the account's Drive Trash with the returned continuation cursor",
        &[],
        &["parent", "cursor"],
    ),
    (
        "resolve_favorite",
        "Resolve a Drive shortcut from the account's Favorites to an Explorer node",
        &["favorite"],
        &[],
    ),
];
const WRITE_TOOLS: &[ToolSpec] = &[
    (
        "sync_down",
        "Download and pin an Explorer item locally",
        &["node"],
        &[],
    ),
    (
        "sync_up",
        "Upload a known local Explorer item",
        &["node"],
        &[],
    ),
    (
        "sync_clear",
        "Upload and verify an Explorer item before clearing its local replica",
        &["node"],
        &[],
    ),
    ("rename", "Rename one Explorer item", &["node", "name"], &[]),
    (
        "copy",
        "Copy an Explorer item into another folder of the same account",
        &["node", "destination"],
        &[],
    ),
    (
        "move",
        "Move an Explorer item into another folder of the same account",
        &["node", "destination"],
        &[],
    ),
];

impl ServerHandler for ExplorerServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("opendrive", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let writes = self
            .grant
            .account
            .is_some_and(|account| self.grant.authorize(&self.bridge, account, true).is_ok());
        let tools = READ_TOOLS
            .iter()
            .chain(WRITE_TOOLS.iter().filter(|_| writes))
            .map(|&(name, description, required, optional)| {
                let properties: JsonObject = required
                    .iter()
                    .chain(optional)
                    .map(|&field| {
                        let kind = match field {
                            "name" | "cursor" | "parent" => "string",
                            "shared" => "boolean",
                            _ => "integer",
                        };
                        (field.to_owned(), json!({"type": kind}))
                    })
                    .collect();
                let schema =
                    json!({"type": "object", "properties": properties, "required": required,
                    "additionalProperties": false})
                    .as_object()
                    .cloned()
                    .expect("schema is an object");
                Tool::new(name, description, schema)
            })
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name;
        let args = request.arguments.unwrap_or_default();
        let server = self.clone();
        let result = match Arc::clone(&self.operations).try_acquire_owned() {
            Ok(permit) => tokio::task::spawn_blocking(move || {
                let _permit = permit;
                server.execute(&name, args)
            })
            .await
            .unwrap_or(Err("OpenDrive operation could not finish")),
            Err(_) => Err("OpenDrive is busy with another MCP operation"),
        };
        Ok(match result {
            Ok(value) => CallToolResult::structured(value),
            Err(error) => CallToolResult::structured_error(json!({"error": error})),
        }
        .into())
    }
}

impl ExplorerServer {
    pub(super) fn new(bridge: Bridge, grant: SessionGrant) -> Self {
        Self {
            bridge,
            grant,
            operations: Arc::new(Semaphore::new(1)),
            require_mount: false,
            pages: Arc::default(),
        }
    }

    pub(super) fn with_desktop_mount(mut self) -> Self {
        self.require_mount = true;
        self
    }

    pub(super) fn execute(&self, name: &str, args: JsonObject) -> Result<Value, &'static str> {
        let (write, spec) = READ_TOOLS
            .iter()
            .find(|tool| tool.0 == name)
            .map(|tool| (false, tool))
            .or_else(|| {
                WRITE_TOOLS
                    .iter()
                    .find(|tool| tool.0 == name)
                    .map(|tool| (true, tool))
            })
            .ok_or("Unknown OpenDrive MCP tool")?;
        if args
            .keys()
            .any(|key| !spec.2.contains(&key.as_str()) && !spec.3.contains(&key.as_str()))
        {
            return Err("Unexpected tool arguments");
        }
        let args: Arguments =
            serde_json::from_value(Value::Object(args)).map_err(|_| "Invalid tool arguments")?;
        if name == "diagnostics" {
            let snapshot = self.bridge.state_snapshot();
            return Ok(json!({"version": env!("CARGO_PKG_VERSION"), "sync": snapshot.stats}));
        }
        let account = self
            .grant
            .account
            .ok_or("Launch MCP with an explicit account to access Drive")?;
        self.grant.authorize(&self.bridge, account, write)?;
        if !write {
            return self.read_listing(account, name, args);
        }
        if self.require_mount && !self.bridge.mounts().is_account_mounted(account) {
            return Err(
                "The desktop account mount is unavailable; wait for the account to connect",
            );
        }
        let check = |id: NodeId| {
            self.bridge
                .account_node(account, id)
                .ok()
                .filter(|node| !node.trashed)
                .ok_or("Item is unavailable in this account")
        };
        let node = args.node.ok_or("A node is required")?;
        check(node)?;
        let failed = |_| "OpenDrive could not complete the operation";
        match name {
            "sync_down" => Ok(json!(
                self.bridge
                    .explorer_sync_down(account, node)
                    .map_err(failed)?
                    .0
            )),
            "sync_up" | "sync_clear" => Ok(json!(self
                .bridge
                .explorer_sync_selection(account, node, name == "sync_clear")
                .map_err(failed)?)),
            "rename" => {
                let name = args
                    .name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .ok_or("A new name is required")?;
                let item = self
                    .bridge
                    .explorer_rename_item(account, node, name)
                    .map_err(failed)?;
                Ok(json!({"node": item.id, "name": item.name}))
            }
            "copy" | "move" => {
                let destination = args.destination.ok_or("A destination folder is required")?;
                if !check(destination)?.is_folder() {
                    return Err("Destination is not a folder");
                }
                let item = if name == "copy" {
                    self.bridge.explorer_copy_item(account, node, destination)
                } else {
                    self.bridge.explorer_move_item(account, node, destination)
                }
                .map_err(failed)?;
                Ok(json!({"node": item.id, "name": item.name}))
            }
            _ => Err("Unknown OpenDrive MCP tool"),
        }
    }
}

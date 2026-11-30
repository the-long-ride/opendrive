//! Account-scoped MCP listings and bounded folder snapshots.

use super::server::{Arguments, ExplorerServer};
use crate::runtime::explorer_ops::ExplorerEntry;
use opendrive_sync::NodeId;
use serde_json::{json, Value};
use std::collections::VecDeque;
use uuid::Uuid;

const PAGE_SIZE: usize = 100;
const SNAPSHOT_COUNT: usize = 8;

#[derive(Default)]
pub(super) struct FolderPages(VecDeque<(Uuid, NodeId, Vec<ExplorerEntry>)>);

fn entry_json(entry: &ExplorerEntry) -> Value {
    json!({
        "node": entry.id, "name": entry.name, "folder": entry.is_folder, "mime": entry.mime,
        "size": entry.size, "modified_ms": entry.modified_ms
    })
}

impl FolderPages {
    fn page(token: Uuid, folder: NodeId, entries: &[ExplorerEntry], offset: usize) -> Value {
        let page: Vec<_> = entries
            .iter()
            .skip(offset)
            .take(PAGE_SIZE)
            .map(entry_json)
            .collect();
        let next = offset.saturating_add(page.len());
        json!({
            "folder": folder, "items": page,
            "next_cursor": (next < entries.len()).then(|| format!("{token}:{next}"))
        })
    }

    fn first(&mut self, folder: NodeId, entries: Vec<ExplorerEntry>) -> Value {
        let token = Uuid::new_v4();
        let page = Self::page(token, folder, &entries, 0);
        if entries.len() > PAGE_SIZE {
            if self.0.len() == SNAPSHOT_COUNT {
                self.0.pop_front();
            }
            self.0.push_back((token, folder, entries));
        }
        page
    }

    fn next(&self, cursor: &str) -> Result<Value, &'static str> {
        let invalid = "Folder cursor is invalid or expired; list the folder again";
        let (token, offset) = cursor.split_once(':').ok_or(invalid)?;
        let token = Uuid::parse_str(token).map_err(|_| invalid)?;
        let offset = offset.parse::<usize>().map_err(|_| invalid)?;
        let (_, folder, entries) = self
            .0
            .iter()
            .find(|snapshot| snapshot.0 == token)
            .ok_or(invalid)?;
        Ok(Self::page(token, *folder, entries, offset))
    }
}

impl ExplorerServer {
    pub(super) fn read_listing(
        &self,
        account: Uuid,
        tool: &str,
        args: Arguments,
    ) -> Result<Value, &'static str> {
        match tool {
            "list_folder" => self.list_folder(account, args),
            "list_favorites" => {
                let entries = self
                    .bridge
                    .explorer_favorites(account)
                    .map_err(|_| "Favorites are unavailable")?;
                let offset = args.offset.unwrap_or(0);
                let mut children = entries
                    .iter()
                    .filter(|item| item.parent_id == args.favorite)
                    .skip(offset);
                let page: Vec<_> = children.by_ref().take(PAGE_SIZE).map(|item| {
                    json!({"favorite": item.id, "name": item.name, "folder": item.is_folder()})
                }).collect();
                Ok(
                    json!({"items": page, "next_offset": children.next().map(|_| offset + PAGE_SIZE)}),
                )
            }
            "resolve_favorite" => self
                .bridge
                .explorer_resolve_favorite(account, args.favorite.ok_or("A favorite is required")?)
                .map(|entry| entry_json(&entry))
                .map_err(|_| "Favorite target is unavailable"),
            "list_trash" => {
                let page = self
                    .bridge
                    .explorer_trash(account, args.parent.as_deref(), args.cursor.as_deref())
                    .map_err(|_| "Drive Trash could not be listed")?;
                let entries: Vec<_> = page.files.iter().map(|item| json!({
                    "id": item.id, "name": item.name, "mime": item.mime_type, "size": item.size,
                    "modified": item.modified_time
                })).collect();
                Ok(json!({"items": entries, "next_cursor": page.next_page_token}))
            }
            _ => Err("Unknown OpenDrive MCP tool"),
        }
    }

    fn list_folder(&self, account: Uuid, args: Arguments) -> Result<Value, &'static str> {
        let shared = args.shared.unwrap_or(false);
        if let Some(cursor) = args.cursor {
            if args.folder.is_some() || shared {
                return Err("Use the folder cursor on its own");
            }
            return self.pages.lock().expect("folder pages lock").next(&cursor);
        }
        let folder = match args.folder {
            Some(folder) => {
                if shared {
                    return Err("Choose a folder or the Shared with me root");
                }
                let node = self
                    .bridge
                    .account_node(account, folder)
                    .map_err(|_| "Folder is unavailable")?;
                if node.trashed || !node.is_folder() {
                    return Err("Folder is unavailable");
                }
                Some(folder)
            }
            None if shared => Some(
                self.bridge
                    .explorer_shared_with_me_node(account)
                    .map_err(|_| "Shared folder unavailable")?,
            ),
            None => None,
        };
        let (folder, entries) = self
            .bridge
            .explorer_list(account, folder, true)
            .map_err(|_| "Folder could not be listed")?;
        Ok(self
            .pages
            .lock()
            .expect("folder pages lock")
            .first(folder, entries))
    }
}

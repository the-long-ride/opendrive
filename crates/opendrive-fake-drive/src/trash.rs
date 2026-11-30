//! Explicit and inherited trash state for the fake Drive.

use crate::{http::HttpReq, FakeDrive, FakeExtras, FakeFile};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn has_ancestor(
    files: &HashMap<String, FakeFile>,
    file: &FakeFile,
    predicate: impl Fn(&FakeFile) -> bool,
) -> bool {
    let mut seen = HashSet::new();
    let mut parents: Vec<_> = file.parents.iter().collect();
    while let Some(parent) = parents.pop() {
        if !seen.insert(parent) {
            continue;
        }
        if let Some(parent) = files.get(parent) {
            if predicate(parent) {
                return true;
            }
            parents.extend(&parent.parents);
        }
    }
    false
}

pub(crate) fn is_trashed(files: &HashMap<String, FakeFile>, file: &FakeFile) -> bool {
    file.trashed || has_ancestor(files, file, |ancestor| ancestor.trashed)
}

fn is_owned(extras: &FakeExtras, id: &str) -> bool {
    !extras.shared_with_me.contains(id) && !extras.unowned.contains(id)
}

fn capabilities(extras: &FakeExtras, id: &str) -> (bool, bool) {
    let owned = is_owned(extras, id);
    extras
        .trash_capabilities
        .get(id)
        .copied()
        .unwrap_or((owned, owned))
}

impl FakeDrive {
    pub fn set_trash_capabilities(&self, id: &str, can_delete: bool, can_untrash: bool) {
        self.extras
            .lock()
            .unwrap()
            .trash_capabilities
            .insert(id.into(), (can_delete, can_untrash));
    }

    pub(crate) fn trash_capabilities(&self, id: &str) -> (bool, bool) {
        capabilities(&self.extras.lock().unwrap(), id)
    }

    pub(crate) fn trash_page(&self, req: &HttpReq, parent: Option<&str>) -> Value {
        let shared_drive = parent.and_then(|id| {
            self.extras
                .lock()
                .unwrap()
                .file_shared_drives
                .get(id)
                .cloned()
        });
        if let Some(drive) = shared_drive {
            if req.query.get("corpora").map(String::as_str) != Some("drive")
                || req.query.get("driveId") != Some(&drive)
            {
                return json!({"files":[]});
            }
        }
        let start: usize = req
            .query
            .get("pageToken")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let count: usize = req
            .query
            .get("pageSize")
            .and_then(|s| s.parse().ok())
            .unwrap_or(100);
        let (page, next_page_token) = {
            let files = self.files.lock().unwrap();
            let mut items: Vec<_> = files
                .values()
                .filter(|file| {
                    parent.is_none_or(|id| file.parents.iter().any(|p| p == id))
                        && is_trashed(&files, file)
                })
                .collect();
            items.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
            let end = start.saturating_add(count);
            let next = (end < items.len()).then(|| end.to_string());
            let page = items
                .into_iter()
                .skip(start)
                .take(count)
                .cloned()
                .collect::<Vec<_>>();
            (page, next)
        };
        let files: Vec<_> = page
            .iter()
            .map(|file| {
                let mut value = self.file_to_json(file);
                let (can_delete, can_untrash) = self.trash_capabilities(&file.id);
                value["capabilities"] = json!({"canDelete": can_delete, "canUntrash": can_untrash});
                value
            })
            .collect();
        json!({"files": files, "nextPageToken": next_page_token})
    }

    pub fn set_file_shared_drive(&self, file: &str, drive: &str) {
        self.extras
            .lock()
            .unwrap()
            .file_shared_drives
            .insert(file.into(), drive.into());
    }

    pub(crate) fn delete_file(&self, id: &str) -> u16 {
        let removed_ids = {
            let extras = self.extras.lock().unwrap();
            let mut files = self.files.lock().unwrap();
            if !files.contains_key(id) {
                return 404;
            }
            if !capabilities(&extras, id).0 {
                return 403;
            }
            let ids: HashSet<_> = files
                .values()
                .filter(|file| {
                    file.id == id
                        || (is_owned(&extras, &file.id)
                            && has_ancestor(&files, file, |parent| parent.id == id))
                })
                .map(|file| file.id.clone())
                .collect();
            files.retain(|file_id, file| {
                if ids.contains(file_id) {
                    return false;
                }
                let old_parents = file.parents.len();
                file.parents.retain(|parent| !ids.contains(parent));
                if old_parents > 0 && file.parents.is_empty() {
                    file.parents.push("root".into());
                }
                true
            });
            ids
        };
        for removed in removed_ids {
            self.record_change(removed, true, None);
        }
        204
    }
}

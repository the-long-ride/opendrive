//! Data structures for `opendrive-fake-drive`.

use serde_json::{json, Value};

#[derive(Debug, Clone, Default)]
pub struct FakeFile {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    pub parents: Vec<String>,
    pub trashed: bool,
    pub content: Vec<u8>,
    pub head_revision_id: Option<String>,
}

impl FakeFile {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "mimeType": self.mime_type,
            "size": self.size.to_string(),
            "parents": self.parents,
            "trashed": self.trashed,
            "explicitlyTrashed": self.trashed,
            "headRevisionId": self.head_revision_id.as_deref().unwrap_or("rev-1"),
        })
    }
}

#[derive(Debug, Clone)]
pub struct FakeSharedDrive {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct FakeAbout {
    pub email: String,
    pub display_name: String,
    pub storage_quota: u64,
    pub storage_used: u64,
}

impl Default for FakeAbout {
    fn default() -> Self {
        Self {
            email: "user@example.com".into(),
            display_name: "Test User".into(),
            storage_quota: 15 * 1024 * 1024 * 1024,
            storage_used: 1024,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FakeChange {
    pub token: u64,
    pub file_id: String,
    pub removed: bool,
    pub file: Option<FakeFile>,
}

#[derive(Debug, Clone)]
pub struct UploadSession {
    pub id: String,
    pub file_id: Option<String>,
    pub name: String,
    pub mime_type: String,
    pub parents: Vec<String>,
    pub buffer: Vec<u8>,
}

use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub struct FakeExtras {
    pub photo_url: Option<String>,
    pub shared_with_me: HashSet<String>,
    pub unowned: HashSet<String>,
    pub root_real_id: Option<String>,
    pub shortcuts: HashMap<String, (String, String)>,
    pub assets: HashMap<String, Vec<u8>>,
    pub permission_results: HashMap<String, bool>,
    pub permissions: Vec<(String, String, String)>,
    pub activity: HashMap<String, Vec<Value>>,
    pub activity_delays: HashMap<String, std::time::Duration>,
    pub trash_capabilities: HashMap<String, (bool, bool)>,
    pub file_shared_drives: HashMap<String, String>,
}

pub fn file_to_json(f: &FakeFile, extras: &FakeExtras) -> Value {
    let mut obj = f.to_json();
    let is_swm = extras.shared_with_me.contains(&f.id);
    if let Some(map) = obj.as_object_mut() {
        if let Some(drive) = extras.file_shared_drives.get(&f.id) {
            map.insert("driveId".into(), Value::String(drive.clone()));
        }
        if is_swm {
            map.insert(
                "sharedWithMeTime".into(),
                Value::String("2026-01-01T00:00:00.000Z".into()),
            );
        }
        map.insert(
            "ownedByMe".into(),
            Value::Bool(!is_swm && !extras.unowned.contains(&f.id)),
        );
        if let Some((tid, tmime)) = extras.shortcuts.get(&f.id) {
            map.insert(
                "shortcutDetails".into(),
                json!({ "targetId": tid, "targetMimeType": tmime }),
            );
        }
    }
    obj
}
pub(crate) fn bump_rev(prev: Option<&str>) -> String {
    let n = prev
        .and_then(|s| s.strip_prefix("rev-"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    format!("rev-{}", n + 1)
}

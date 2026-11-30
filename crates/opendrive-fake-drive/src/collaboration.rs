//! Fake Drive owner, revision, and permission endpoints for Explorer tests.

use crate::{http::HttpReq, FakeDrive, FakeFile};
use serde_json::{json, Value};

fn activity_item(request: &HttpReq) -> Option<String> {
    let body = serde_json::from_slice::<Value>(&request.body).ok()?;
    let key = body["itemName"]
        .as_str()
        .or_else(|| body["ancestorName"].as_str())?;
    key.strip_prefix("items/").map(str::to_owned)
}

impl FakeDrive {
    pub fn set_activity_delay(&self, item_id: &str, delay: std::time::Duration) {
        self.extras
            .lock()
            .unwrap()
            .activity_delays
            .insert(item_id.into(), delay);
    }

    pub(crate) fn activity_delay(&self, request: &HttpReq) -> Option<std::time::Duration> {
        if request.method != "POST" || request.path != "/v2/activity:query" {
            return None;
        }
        self.extras
            .lock()
            .unwrap()
            .activity_delays
            .get(&activity_item(request)?)
            .copied()
    }

    pub fn set_activity(&self, item_id: &str, events: Vec<Value>) {
        self.extras
            .lock()
            .unwrap()
            .activity
            .insert(item_id.into(), events);
    }

    pub(crate) fn activity_response(&self, request: &HttpReq) -> Value {
        let extras = self.extras.lock().unwrap();
        let events = activity_item(request)
            .and_then(|id| extras.activity.get(&id))
            .cloned()
            .unwrap_or_default();
        json!({"activities": events})
    }

    pub fn set_permission_result(&self, email: &str, allowed: bool) {
        self.extras
            .lock()
            .unwrap()
            .permission_results
            .insert(email.into(), allowed);
    }

    pub fn granted_permissions(&self) -> Vec<(String, String, String)> {
        self.extras.lock().unwrap().permissions.clone()
    }

    pub(crate) fn add_file_details(&self, file: &FakeFile, value: &mut Value) {
        let owner = self.about();
        value["owners"] = json!([{"displayName": owner.display_name, "emailAddress": owner.email}]);
        value["webViewLink"] = json!(format!("https://drive.google.com/open?id={}", file.id));
        let (can_delete, can_untrash) = self.trash_capabilities(&file.id);
        value["capabilities"] = json!({
            "canShare": value["trashed"].as_bool() == Some(false),
            "canDownload": true,
            "canDelete": can_delete,
            "canUntrash": can_untrash,
        });
    }

    pub(crate) fn collaboration_response(&self, request: &HttpReq) -> Option<(u16, Value)> {
        let (id, operation) = request
            .path
            .strip_prefix("/drive/v3/files/")?
            .split_once('/')?;
        match (request.method.as_str(), operation) {
            ("GET", "revisions") => {
                let Some(file) = self.get_file(id) else {
                    return Some((404, json!({})));
                };
                let revisions: Vec<_> = file
                    .head_revision_id
                    .into_iter()
                    .map(|id| json!({"id": id, "modifiedTime": "2026-11-28T02:00:00Z"}))
                    .collect();
                Some((200, json!({"revisions": revisions})))
            }
            ("POST", "permissions") => {
                if self.get_file(id).is_none_or(|f| f.trashed) {
                    return Some((404, json!({})));
                }
                let body = serde_json::from_slice::<Value>(&request.body).ok()?;
                let email = body["emailAddress"].as_str()?;
                let role = body["role"].as_str()?;
                let mut extras = self.extras.lock().unwrap();
                if extras.permission_results.get(email) == Some(&false) {
                    return Some((403, json!({})));
                }
                extras
                    .permissions
                    .push((id.into(), email.into(), role.into()));
                Some((200, json!({"id": email})))
            }
            _ => None,
        }
    }
}

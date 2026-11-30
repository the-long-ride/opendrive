//! Bounded preview reads and Drive Activity v2 queries.

use crate::{DriveClient, DriveError, Result};
use reqwest::{header::RANGE, Response, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

const ACTIVITY_ENDPOINT: &str = "https://driveactivity.googleapis.com/v2/activity:query";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ACTIVITY_EVENTS: usize = 15;
const MAX_ACTIVITY_PAGES: usize = 4;

#[derive(Debug, Copy, Clone)]
pub enum PreviewKind {
    Image,
    TextExcerpt,
}

impl PreviewKind {
    pub const IMAGE_BYTE_LIMIT: usize = 8 * 1024 * 1024;

    fn byte_limit(self) -> usize {
        match self {
            Self::Image => Self::IMAGE_BYTE_LIMIT,
            Self::TextExcerpt => 4096,
        }
    }

    fn allows_prefix(self) -> bool {
        matches!(self, Self::TextExcerpt)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActivityError {
    #[error("Drive Activity needs authorization")]
    ConsentRequired,
    #[error("Drive Activity API is disabled")]
    ApiDisabled,
    #[error("Drive Activity is unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveActivity {
    action: String,
    pub target: Option<String>,
    pub time: Option<String>,
}

impl DriveActivity {
    pub fn label(&self) -> &'static str {
        match self.action.as_str() {
            "create" => "Created",
            "edit" => "Edited",
            "move" => "Moved",
            "rename" => "Renamed",
            "delete" => "Deleted",
            "restore" => "Restored",
            "permissionChange" => "Changed permissions",
            "comment" => "Commented",
            "dlpChange" => "Changed data protection",
            "reference" => "Referenced",
            "settingsChange" => "Changed settings",
            "appliedLabelChange" => "Changed labels",
            _ => "Updated",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawActivity {
    #[serde(default)]
    primary_action_detail: BTreeMap<String, Value>,
    #[serde(default)]
    targets: Vec<Value>,
    timestamp: Option<String>,
    time_range: Option<TimeRange>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimeRange {
    end_time: Option<String>,
}

impl From<RawActivity> for DriveActivity {
    fn from(value: RawActivity) -> Self {
        Self {
            action: value
                .primary_action_detail
                .into_keys()
                .next()
                .unwrap_or_default(),
            target: value.targets.iter().find_map(|target| {
                target
                    .pointer("/driveItem/title")
                    .or_else(|| target.pointer("/drive/title"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }),
            time: value
                .timestamp
                .or_else(|| value.time_range.and_then(|range| range.end_time)),
        }
    }
}

impl DriveClient {
    pub fn with_activity_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.activity_endpoint = Some(endpoint.into());
        self
    }

    pub async fn recent_activity(
        &self,
        file_id: &str,
        is_folder: bool,
    ) -> std::result::Result<Vec<DriveActivity>, ActivityError> {
        self.file_api_url(file_id)
            .map_err(|_| ActivityError::Unavailable)?;
        tokio::time::timeout(REQUEST_TIMEOUT, self.activity_pages(file_id, is_folder))
            .await
            .unwrap_or(Err(ActivityError::Unavailable))
    }

    async fn activity_pages(
        &self,
        file_id: &str,
        is_folder: bool,
    ) -> std::result::Result<Vec<DriveActivity>, ActivityError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ActivityPage {
            #[serde(default)]
            activities: Vec<RawActivity>,
            next_page_token: Option<String>,
        }
        let key = if is_folder {
            "ancestorName"
        } else {
            "itemName"
        };
        let mut body = json!({(key): format!("items/{file_id}"), "pageSize": MAX_ACTIVITY_EVENTS,
            "consolidationStrategy": {"none": {}}});
        let mut events = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..MAX_ACTIVITY_PAGES {
            let response = self
                .send_authed_response(|token| {
                    self.http
                        .post(
                            self.activity_endpoint
                                .as_deref()
                                .unwrap_or(ACTIVITY_ENDPOINT),
                        )
                        .bearer_auth(token)
                        .json(&body)
                })
                .await
                .map_err(|_| ActivityError::Unavailable)?;
            if !response.status().is_success() {
                return Err(classify_activity_error(response).await);
            }
            let page: ActivityPage = response
                .json()
                .await
                .map_err(|_| ActivityError::Unavailable)?;
            events.extend(
                page.activities
                    .into_iter()
                    .take(MAX_ACTIVITY_EVENTS - events.len())
                    .map(DriveActivity::from),
            );
            if events.len() == MAX_ACTIVITY_EVENTS {
                break;
            }
            let Some(next) = page
                .next_page_token
                .filter(|next| !next.is_empty() && seen.insert(next.clone()))
            else {
                break;
            };
            body["pageToken"] = next.into();
        }
        Ok(events)
    }

    pub async fn thumbnail_bytes(&self, link: &str) -> Result<Vec<u8>> {
        let url = trusted_thumbnail_url(link)?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(http_error)?;
        let response = self
            .send_authed(|token| {
                client
                    .get(url.clone())
                    .timeout(REQUEST_TIMEOUT)
                    .bearer_auth(token)
            })
            .await?;
        read_preview(response, PreviewKind::Image).await
    }

    pub async fn preview_file_bytes(&self, file_id: &str, kind: PreviewKind) -> Result<Vec<u8>> {
        let url = self.file_api_url(file_id)?;
        let limit = kind.byte_limit();
        let range = format!("bytes=0-{}", limit - 1);
        let response = self
            .send_authed(|token| {
                self.http
                    .get(&url)
                    .timeout(REQUEST_TIMEOUT)
                    .bearer_auth(token)
                    .query(&[("alt", "media"), ("supportsAllDrives", "true")])
                    .header(RANGE, &range)
            })
            .await?;
        read_preview(response, kind).await
    }
}

fn trusted_thumbnail_url(link: &str) -> Result<Url> {
    let url = Url::parse(link).map_err(|_| DriveError::Other("Invalid thumbnail URL".into()))?;
    if url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            host == "drive.google.com" || host.ends_with(".googleusercontent.com")
        })
    {
        Ok(url)
    } else {
        Err(DriveError::Other("Unsupported Drive thumbnail host".into()))
    }
}

async fn classify_activity_error(response: Response) -> ActivityError {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return ActivityError::ConsentRequired;
    }
    if status != reqwest::StatusCode::FORBIDDEN {
        return ActivityError::Unavailable;
    }
    let body = response.json::<Value>().await.unwrap_or_default();
    let reason = ["/error/details", "/error/errors"]
        .into_iter()
        .flat_map(|path| {
            body.pointer(path)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter_map(|item| item.get("reason").and_then(Value::as_str));
    for reason in reason {
        match reason {
            "SERVICE_DISABLED" | "accessNotConfigured" => return ActivityError::ApiDisabled,
            "ACCESS_TOKEN_SCOPE_INSUFFICIENT" => return ActivityError::ConsentRequired,
            _ => {}
        }
    }
    ActivityError::Unavailable
}

async fn read_preview(mut response: Response, kind: PreviewKind) -> Result<Vec<u8>> {
    let limit = kind.byte_limit();
    let allow_prefix = kind.allows_prefix();
    if !allow_prefix && response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(DriveError::Other("Preview image is too large".into()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(http_error)? {
        let remaining = limit - bytes.len();
        if chunk.len() > remaining && !allow_prefix {
            return Err(DriveError::Other("Preview image is too large".into()));
        }
        bytes.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
        if allow_prefix && bytes.len() == limit {
            break;
        }
    }
    Ok(bytes)
}

fn http_error(error: reqwest::Error) -> DriveError {
    DriveError::Http(error.without_url().to_string())
}

#[cfg(test)]
#[path = "inspector_tests.rs"]
mod tests;

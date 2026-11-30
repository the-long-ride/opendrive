//! On-demand file metadata, revision history, and individual user permissions.

use crate::client::FILE_FIELDS;
use crate::types::{DriveFile, FileJson};
use crate::{with_backoff, DriveClient, DriveError, Result};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

const PERSON_FIELDS: &str = "displayName,emailAddress,photoLink";
const DETAIL_FIELDS: &str = concat!(
    "id,name,mimeType,description,size,createdTime,modifiedTime,trashed,explicitlyTrashed,",
    "webViewLink,thumbnailLink,driveId,owners(displayName,emailAddress,photoLink),",
    "lastModifyingUser(displayName,emailAddress,photoLink),",
    "capabilities(canShare,canDelete,canUntrash,canDownload)"
);

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrivePerson {
    pub display_name: Option<String>,
    pub email_address: Option<String>,
    pub photo_link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileCapabilities {
    pub can_share: bool,
    pub can_delete: bool,
    pub can_untrash: bool,
    pub can_download: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveFileDetails {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub description: Option<String>,
    pub size: Option<String>,
    pub created_time: Option<String>,
    pub modified_time: Option<String>,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    pub explicitly_trashed: bool,
    pub web_view_link: Option<String>,
    pub thumbnail_link: Option<String>,
    pub drive_id: Option<String>,
    #[serde(default)]
    pub owners: Vec<DrivePerson>,
    pub last_modifying_user: Option<DrivePerson>,
    #[serde(default)]
    pub capabilities: FileCapabilities,
}

impl DriveFileDetails {
    pub fn drive_link(&self) -> Option<String> {
        if let Some(link) = self.web_view_link.as_deref() {
            if let Ok(url) = reqwest::Url::parse(link) {
                if url.scheme() == "https"
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(url.host_str(), Some("drive.google.com" | "docs.google.com"))
                {
                    return Some(url.into());
                }
            }
        }
        valid_file_id(&self.id).then(|| format!("https://drive.google.com/open?id={}", self.id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub id: String,
    pub modified_time: Option<String>,
    pub last_modifying_user: Option<DrivePerson>,
    pub original_filename: Option<String>,
    pub size: Option<String>,
    #[serde(default)]
    pub keep_forever: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionPage {
    #[serde(default)]
    pub revisions: Vec<Revision>,
    pub next_page_token: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShareRole {
    #[default]
    Viewer,
    Commenter,
    Editor,
}

impl ShareRole {
    pub const ALL: [Self; 3] = [Self::Viewer, Self::Commenter, Self::Editor];

    pub fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Viewer",
            Self::Commenter => "Commenter",
            Self::Editor => "Editor",
        }
    }

    fn drive_role(self) -> &'static str {
        match self {
            Self::Viewer => "reader",
            Self::Commenter => "commenter",
            Self::Editor => "writer",
        }
    }
}

fn valid_file_id(file_id: &str) -> bool {
    !file_id.is_empty()
        && file_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl DriveClient {
    pub(crate) fn file_api_url(&self, file_id: &str) -> Result<String> {
        if !valid_file_id(file_id) {
            return Err(DriveError::Other("Invalid Drive file ID".into()));
        }
        Ok(format!("{}/files/{file_id}", self.api_base))
    }

    pub async fn file_details(&self, file_id: &str) -> Result<DriveFileDetails> {
        let url = self.file_api_url(file_id)?;
        with_backoff(
            || {
                self.send_authed_json(|token| {
                    self.http
                        .get(&url)
                        .timeout(REQUEST_TIMEOUT)
                        .bearer_auth(token)
                        .query(&[("supportsAllDrives", "true"), ("fields", DETAIL_FIELDS)])
                })
            },
            5,
        )
        .await
    }

    pub async fn file_metadata(&self, file_id: &str) -> Result<DriveFile> {
        let url = self.file_api_url(file_id)?;
        let file: FileJson = with_backoff(
            || {
                self.send_authed_json(|token| {
                    self.http
                        .get(&url)
                        .timeout(REQUEST_TIMEOUT)
                        .bearer_auth(token)
                        .query(&[("supportsAllDrives", "true"), ("fields", FILE_FIELDS)])
                })
            },
            5,
        )
        .await?;
        Ok(file.into())
    }

    pub async fn list_revisions(
        &self,
        file_id: &str,
        page_token: Option<&str>,
    ) -> Result<RevisionPage> {
        let url = format!("{}/revisions", self.file_api_url(file_id)?);
        let fields = format!(
            "nextPageToken,revisions(id,modifiedTime,lastModifyingUser({PERSON_FIELDS}),originalFilename,size,keepForever)"
        );
        with_backoff(
            || {
                self.send_authed_json(|token| {
                    let request = self
                        .http
                        .get(&url)
                        .timeout(REQUEST_TIMEOUT)
                        .bearer_auth(token)
                        .query(&[("pageSize", "50"), ("fields", fields.as_str())]);
                    match page_token {
                        Some(page) => request.query(&[("pageToken", page)]),
                        None => request,
                    }
                })
            },
            5,
        )
        .await
    }

    pub async fn share_with_user(&self, file_id: &str, email: &str, role: ShareRole) -> Result<()> {
        let url = format!("{}/permissions", self.file_api_url(file_id)?);
        let body = json!({"type": "user", "role": role.drive_role(), "emailAddress": email});
        self.send_authed(|token| {
            self.http
                .post(&url)
                .timeout(REQUEST_TIMEOUT)
                .bearer_auth(token)
                .query(&[
                    ("supportsAllDrives", "true"),
                    ("sendNotificationEmail", "true"),
                    ("fields", "id"),
                ])
                .json(&body)
        })
        .await?;
        Ok(())
    }
}

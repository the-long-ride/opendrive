//! Drive v3 Trash browsing and capability-checked mutations.

use crate::{with_backoff, DriveClient, DriveError, DriveFileDetails, Result};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const TRASH_FIELDS: &str = concat!(
    "nextPageToken,files(id,name,mimeType,size,modifiedTime,driveId,trashed,explicitlyTrashed,",
    "capabilities(canDelete,canUntrash))"
);

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashPage {
    #[serde(default)]
    pub files: Vec<DriveFileDetails>,
    pub next_page_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStatus {
    Restored,
    ParentInTrash,
}

impl DriveClient {
    /// The root page includes explicitly trashed items. Folder pages include inherited trash.
    /// A filtered page can be empty while Drive still provides a continuation token.
    pub async fn list_trashed(
        &self,
        parent: Option<&str>,
        page_token: Option<&str>,
    ) -> Result<TrashPage> {
        let (query, shared_drive) = match parent {
            Some(id) => {
                let folder = self.file_details(id).await?;
                (
                    format!("trashed = true and '{id}' in parents"),
                    folder.drive_id,
                )
            }
            None => ("trashed = true".into(), None),
        };
        let url = format!("{}/files", self.api_base);
        let mut page: TrashPage = with_backoff(
            || {
                self.send_authed_json(|token| {
                    let request = self
                        .http
                        .get(&url)
                        .timeout(REQUEST_TIMEOUT)
                        .bearer_auth(token)
                        .query(&[
                            ("q", query.as_str()),
                            ("fields", TRASH_FIELDS),
                            ("pageSize", "100"),
                            ("orderBy", "name"),
                            ("supportsAllDrives", "true"),
                            ("includeItemsFromAllDrives", "true"),
                        ]);
                    let request = if let Some(drive) = &shared_drive {
                        request.query(&[("corpora", "drive"), ("driveId", drive.as_str())])
                    } else {
                        request
                    };
                    if let Some(token) = page_token {
                        request.query(&[("pageToken", token)])
                    } else {
                        request
                    }
                })
            },
            5,
        )
        .await?;
        page.files
            .retain(|file| file.trashed && (parent.is_some() || file.explicitly_trashed));
        Ok(page)
    }

    pub async fn restore_trashed(&self, file_id: &str) -> Result<RestoreStatus> {
        #[derive(Deserialize)]
        struct RestoreResponse {
            #[serde(default)]
            trashed: bool,
        }
        let url = self.file_api_url(file_id)?;
        let file = self.file_details(file_id).await?;
        if !file.trashed || !file.explicitly_trashed || !file.capabilities.can_untrash {
            return Err(DriveError::Other("Drive item cannot be restored".into()));
        }
        let result: RestoreResponse = self
            .send_authed_json(|token| {
                self.http
                    .patch(&url)
                    .timeout(REQUEST_TIMEOUT)
                    .bearer_auth(token)
                    .query(&[("supportsAllDrives", "true"), ("fields", "id,trashed")])
                    .json(&json!({"trashed": false}))
            })
            .await?;
        if result.trashed {
            Ok(RestoreStatus::ParentInTrash)
        } else {
            Ok(RestoreStatus::Restored)
        }
    }

    pub async fn delete_trashed_permanently(&self, file_id: &str) -> Result<()> {
        let url = self.file_api_url(file_id)?;
        let file = self.file_details(file_id).await?;
        if !file.trashed || !file.capabilities.can_delete {
            return Err(DriveError::Other(
                "Drive item cannot be permanently deleted from Trash".into(),
            ));
        }
        self.send_authed(|token| {
            self.http
                .delete(&url)
                .timeout(REQUEST_TIMEOUT)
                .bearer_auth(token)
                .query(&[("supportsAllDrives", "true")])
        })
        .await?;
        Ok(())
    }
}

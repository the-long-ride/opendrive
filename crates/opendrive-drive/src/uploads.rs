//! Drive v3 resumable content uploads.

use crate::client::{DriveClient, FILE_FIELDS};
use crate::types::{DriveError, DriveFile, FileJson, Result};

impl DriveClient {
    pub async fn create_resumable(&self, metadata: &serde_json::Value) -> Result<String> {
        self.start_resumable(reqwest::Method::POST, "files", metadata)
            .await
    }

    pub async fn update_resumable(
        &self,
        file_id: &str,
        metadata: &serde_json::Value,
    ) -> Result<String> {
        self.file_api_url(file_id)?;
        self.start_resumable(
            reqwest::Method::PATCH,
            &format!("files/{file_id}"),
            metadata,
        )
        .await
    }

    async fn start_resumable(
        &self,
        method: reqwest::Method,
        path: &str,
        metadata: &serde_json::Value,
    ) -> Result<String> {
        let resp = self
            .send_authed(|tok| {
                self.http
                    .request(method.clone(), format!("{}/{path}", self.upload_base))
                    .bearer_auth(tok)
                    .query(&[
                        ("uploadType", "resumable"),
                        ("supportsAllDrives", "true"),
                        ("fields", FILE_FIELDS),
                    ])
                    .header("Content-Type", "application/json; charset=UTF-8")
                    .json(metadata)
            })
            .await?;
        resp.headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
            .ok_or_else(|| DriveError::Other("missing Location header".into()))
    }

    pub async fn upload_chunk(
        &self,
        session_uri: &str,
        offset: u64,
        total: u64,
        data: &[u8],
    ) -> Result<Option<DriveFile>> {
        let range = if data.is_empty() {
            format!("bytes */{total}")
        } else {
            let end = offset + data.len() as u64 - 1;
            format!("bytes {offset}-{end}/{total}")
        };
        let resp = self
            .http
            .put(session_uri)
            .header("Content-Length", data.len().to_string())
            .header("Content-Range", range)
            .body(data.to_vec())
            .send()
            .await
            .map_err(|e| DriveError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        if matches!(status, 200 | 201 | 308) {
            if let Some(meter) = &self.transfer_meter {
                meter.record_upload(data.len() as u64);
            }
        }
        if status == 308 {
            return Ok(None);
        }
        if status == 200 || status == 201 {
            let f: FileJson = resp
                .json()
                .await
                .map_err(|e| DriveError::Http(e.to_string()))?;
            return Ok(Some(f.into()));
        }
        self.check(resp).await?;
        Err(DriveError::Http(format!("unexpected status {status}")))
    }
}

//! Explorer metadata, preview payloads, and separately authorized Activity reads.

use super::bridge::Bridge;
use super::bridge_types::str_err;
use super::explorer_helpers::block_on_rt;
use super::image_decode::decode_bounded;
use opendrive_drive::{ActivityError, DriveActivity, DriveClient, DriveFileDetails, PreviewKind};
use opendrive_sync::NodeId;
use std::time::Duration;
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug)]
pub enum Preview {
    Loading,
    Image(image::DynamicImage),
    Text(String),
    Unavailable,
}

#[derive(Debug)]
pub enum RecentActivity {
    Loading,
    ApiDisabled,
    ConsentRequired,
    Unavailable,
    Events(Vec<DriveActivity>),
}

#[derive(Debug)]
pub struct InspectorData {
    pub file: DriveFileDetails,
    pub preview: Preview,
    pub activity: RecentActivity,
}

pub(crate) enum InspectorProgress {
    Metadata(Box<InspectorData>),
    Preview(Preview),
    Activity(RecentActivity),
}

impl Bridge {
    pub(crate) fn inspect_explorer_item(
        &self,
        account_id: Uuid,
        node_id: NodeId,
        mut cancel: oneshot::Receiver<()>,
        publish: impl Fn(InspectorProgress) + Sync,
    ) -> Result<(), String> {
        let node = self.collaboration_item(account_id, node_id)?;
        let (runtime, drive) = self.explorer_drive(account_id)?;
        let activity_enabled = self.with_controller(|ctrl| {
            ctrl.settings
                .explorer_activity_accounts
                .contains(&account_id)
        });
        block_on_rt(runtime.handle(), async {
            let work = async {
                let file = tokio::time::timeout(
                    Duration::from_secs(8),
                    drive.file_details(&node.drive_id),
                )
                .await
                .map_err(|_| "Drive metadata request timed out".to_string())?
                .map_err(str_err)?;
                let folder = node.is_folder();
                publish(InspectorProgress::Metadata(Box::new(InspectorData {
                    file: file.clone(),
                    preview: if folder {
                        Preview::Unavailable
                    } else {
                        Preview::Loading
                    },
                    activity: if activity_enabled {
                        RecentActivity::Loading
                    } else {
                        RecentActivity::ConsentRequired
                    },
                })));
                let preview = async {
                    if !folder {
                        let preview = tokio::time::timeout(
                            Duration::from_secs(12),
                            load_preview(&drive, &file),
                        )
                        .await
                        .unwrap_or(Preview::Unavailable);
                        publish(InspectorProgress::Preview(preview));
                    }
                };
                let activity = async {
                    if activity_enabled {
                        publish(InspectorProgress::Activity(
                            load_activity(&drive, &node.drive_id, folder).await,
                        ));
                    }
                };
                tokio::join!(preview, activity);
                Ok(())
            };
            tokio::select! {
                biased;
                _ = &mut cancel => Ok(()),
                result = work => result,
            }
        })
    }
}

async fn load_preview(drive: &DriveClient, file: &DriveFileDetails) -> Preview {
    if file.trashed {
        return Preview::Unavailable;
    }
    let text = file.mime_type.starts_with("text/")
        || matches!(
            file.mime_type.as_str(),
            "application/json" | "application/xml"
        );
    if text && file.capabilities.can_download {
        if let Ok(bytes) = drive
            .preview_file_bytes(&file.id, PreviewKind::TextExcerpt)
            .await
        {
            let text = String::from_utf8_lossy(&bytes)
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect::<String>();
            if !text.trim().is_empty() {
                return Preview::Text(text);
            }
        }
    }
    let full_image = matches!(file.mime_type.as_str(), "image/png" | "image/jpeg")
        && file.capabilities.can_download
        && file
            .size
            .as_deref()
            .and_then(|n| n.parse::<usize>().ok())
            .is_some_and(|n| n <= PreviewKind::IMAGE_BYTE_LIMIT);
    if full_image {
        if let Ok(Ok(bytes)) = tokio::time::timeout(
            Duration::from_secs(6),
            drive.preview_file_bytes(&file.id, PreviewKind::Image),
        )
        .await
        {
            if let Some(image) = decode_bounded(&bytes, 8192, 96) {
                return Preview::Image(image);
            }
        }
    }
    if let Some(thumbnail) = &file.thumbnail_link {
        if let Ok(bytes) = drive.thumbnail_bytes(thumbnail).await {
            if let Some(image) = decode_bounded(&bytes, 4096, 32) {
                return Preview::Image(image);
            }
        }
    }
    Preview::Unavailable
}

async fn load_activity(drive: &DriveClient, file_id: &str, folder: bool) -> RecentActivity {
    match drive.recent_activity(file_id, folder).await {
        Ok(events) => RecentActivity::Events(events),
        Err(ActivityError::ConsentRequired) => RecentActivity::ConsentRequired,
        Err(ActivityError::ApiDisabled) => RecentActivity::ApiDisabled,
        Err(ActivityError::Unavailable) => RecentActivity::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendrive_fake_drive::{FakeDrive, FakeDriveServer, FakeFile};
    use std::sync::Arc;

    #[tokio::test]
    async fn original_image_preview_requires_a_known_safe_size_and_download_access() {
        let fake = Arc::new(FakeDrive::new());
        let mut image = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(12, 8)
            .write_to(&mut image, image::ImageFormat::Jpeg)
            .unwrap();
        let content = image.into_inner();
        let size = content.len() as u64;
        fake.add_file(FakeFile {
            id: "photo".into(),
            name: "photo.jpg".into(),
            mime_type: "image/jpeg".into(),
            content,
            size,
            ..Default::default()
        });
        let (addr, server) = FakeDriveServer::start(fake).await;
        let base = format!("http://{addr}/drive/v3");
        let drive = DriveClient::with_base_urls("token".into(), &base, &base);
        let mut file = drive.file_details("photo").await.unwrap();
        file.thumbnail_link = Some(format!("http://{addr}/thumbnail"));
        assert!(matches!(
            load_preview(&drive, &file).await,
            Preview::Image(image) if image.width() == 12 && image.height() == 8
        ));

        for size in [
            None,
            Some("unknown".into()),
            Some((PreviewKind::IMAGE_BYTE_LIMIT + 1).to_string()),
        ] {
            file.size = size;
            assert!(matches!(
                load_preview(&drive, &file).await,
                Preview::Unavailable
            ));
        }
        file.size = Some(size.to_string());
        file.capabilities.can_download = false;
        assert!(matches!(
            load_preview(&drive, &file).await,
            Preview::Unavailable
        ));
        file.capabilities.can_download = true;
        file.trashed = true;
        assert!(matches!(
            load_preview(&drive, &file).await,
            Preview::Unavailable
        ));
        file.trashed = false;
        file.id = "missing".into();
        assert!(matches!(
            load_preview(&drive, &file).await,
            Preview::Unavailable
        ));
        server.abort();
    }

    #[tokio::test]
    async fn structured_text_preview_strips_control_characters_and_suppresses_empty_text() {
        let fake = Arc::new(FakeDrive::new());
        for (id, content) in [
            ("document", &b"{\n\t\"ok\": true\x00\x07\n}"[..]),
            ("blank", &b"\x00\n \t"[..]),
        ] {
            fake.add_file(FakeFile {
                id: id.into(),
                name: format!("{id}.json"),
                mime_type: "application/json".into(),
                content: content.to_vec(),
                size: content.len() as u64,
                ..Default::default()
            });
        }
        let (addr, server) = FakeDriveServer::start(fake).await;
        let base = format!("http://{addr}/drive/v3");
        let drive = DriveClient::with_base_urls("token".into(), &base, &base);
        let document = drive.file_details("document").await.unwrap();
        assert!(matches!(
            load_preview(&drive, &document).await,
            Preview::Text(text) if text == "{\n\t\"ok\": true\n}"
        ));
        let blank = drive.file_details("blank").await.unwrap();
        assert!(matches!(
            load_preview(&drive, &blank).await,
            Preview::Unavailable
        ));
        server.abort();
    }
}

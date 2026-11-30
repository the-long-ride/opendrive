//! Account-bound collaboration operations shared by native Explorer views.

use super::bridge::Bridge;
use super::bridge_types::str_err;
use super::explorer_helpers::block_on_rt;
use opendrive_drive::{DriveClient, DriveFileDetails, RevisionPage, ShareRole};
use opendrive_store::Node;
use opendrive_sync::{NodeId, SHARED_WITH_ME_DRIVE_ID};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteRecipients(Vec<String>);

impl InviteRecipients {
    pub fn parse(input: &str) -> Result<Self, String> {
        let mut addresses = Vec::new();
        let mut seen = HashSet::new();
        for recipient in input.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
            if recipient.is_empty() {
                continue;
            }
            if !valid_address(recipient) {
                return Err(format!("Invalid email address: {recipient}"));
            }
            if seen.insert(recipient.to_ascii_lowercase()) {
                addresses.push(recipient.into());
            }
            if addresses.len() > 100 {
                return Err("Enter up to 100 email addresses at a time".into());
            }
        }
        if addresses.is_empty() {
            return Err("Enter at least one email address".into());
        }
        Ok(Self(addresses))
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

fn valid_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    address.len() <= 254
        && !local.is_empty()
        && local.len() <= 64
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
        && !local.split('.').any(str::is_empty)
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteResult {
    pub email: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct DriveMutationLocks(Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>);

impl DriveMutationLocks {
    pub(super) fn for_file(&self, file_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.0.lock().expect("Drive file mutation locks");
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(file_id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::default();
        locks.insert(file_id.into(), Arc::downgrade(&lock));
        lock
    }
}

impl Bridge {
    pub(crate) fn collaboration_owner_avatars(
        &self,
        details: &DriveFileDetails,
    ) -> Vec<Option<Vec<u8>>> {
        let Ok(runtime) = self.mounts.ensure_runtime() else {
            return Vec::new();
        };
        block_on_rt(runtime.handle(), async {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(3))
                .build()
                .ok();
            let mut owners = Vec::with_capacity(details.owners.len());
            for owner in &details.owners {
                let photo = match (client.as_ref(), owner.photo_link.as_deref()) {
                    (Some(client), Some(url)) => fetch_owner_avatar(client, url).await,
                    _ => None,
                };
                owners.push(photo);
            }
            owners
        })
    }

    pub(super) fn account_node(&self, account_id: Uuid, node_id: NodeId) -> Result<Node, String> {
        let node = self.get_store_node(node_id)?;
        if node.account_id != account_id {
            return Err("Item belongs to another account".into());
        }
        Ok(node)
    }

    pub(super) fn collaboration_item(
        &self,
        account_id: Uuid,
        node_id: NodeId,
    ) -> Result<Node, String> {
        let node = self.account_node(account_id, node_id)?;
        if node.trashed
            || matches!(
                node.drive_id.as_str(),
                "" | "root" | SHARED_WITH_ME_DRIVE_ID
            )
        {
            return Err("Select a file or folder on Google Drive".into());
        }
        Ok(node)
    }

    pub(super) fn explorer_drive(
        &self,
        account_id: Uuid,
    ) -> Result<(Arc<tokio::runtime::Runtime>, DriveClient), String> {
        let runtime = self.mounts.ensure_runtime()?;
        self.ensure_account_drive_client(account_id, runtime.handle())?;
        let drive = self.engine.drive_client_for(account_id).map_err(str_err)?;
        Ok((runtime, drive))
    }

    pub fn explorer_file_details(
        &self,
        account_id: Uuid,
        node_id: NodeId,
    ) -> Result<DriveFileDetails, String> {
        let node = self.collaboration_item(account_id, node_id)?;
        let (rt, drive) = self.explorer_drive(account_id)?;
        block_on_rt(rt.handle(), drive.file_details(&node.drive_id)).map_err(str_err)
    }

    pub fn explorer_revisions(
        &self,
        account_id: Uuid,
        node_id: NodeId,
        page_token: Option<&str>,
    ) -> Result<RevisionPage, String> {
        let node = self.collaboration_item(account_id, node_id)?;
        if node.is_folder() {
            return Err("Version history is available for files".into());
        }
        let (rt, drive) = self.explorer_drive(account_id)?;
        block_on_rt(
            rt.handle(),
            drive.list_revisions(&node.drive_id, page_token),
        )
        .map_err(str_err)
    }

    pub fn explorer_invite(
        &self,
        account_id: Uuid,
        node_id: NodeId,
        recipients: &InviteRecipients,
        role: ShareRole,
    ) -> Result<Vec<InviteResult>, String> {
        self.ensure_writable_account(account_id)?;
        let node = self.collaboration_item(account_id, node_id)?;
        let (rt, drive) = self.explorer_drive(account_id)?;
        let lock = self.file_mutation_locks.for_file(&node.drive_id);
        block_on_rt(rt.handle(), async {
            let _guard = lock.lock().await;
            self.ensure_writable_account(account_id)?;
            let details = drive.file_details(&node.drive_id).await.map_err(str_err)?;
            if details.trashed || !details.capabilities.can_share {
                return Err("Google Drive does not allow sharing this item".into());
            }
            // Drive does not support concurrent permission changes on one file.
            let mut results = Vec::with_capacity(recipients.as_slice().len());
            for email in recipients.as_slice() {
                let error = match self.ensure_writable_account(account_id) {
                    Err(error) => Some(error),
                    Ok(()) => drive
                        .share_with_user(&node.drive_id, email, role)
                        .await
                        .err()
                        .map(|e| match e {
                            opendrive_drive::DriveError::Auth => "Access denied",
                            opendrive_drive::DriveError::NotFound => "Item not found",
                            opendrive_drive::DriveError::RateLimited => {
                                "Rate limited by Google Drive"
                            }
                            _ => "Google Drive could not confirm this invitation",
                        })
                        .map(str::to_owned),
                };
                results.push(InviteResult {
                    email: email.clone(),
                    error,
                });
            }
            Ok(results)
        })
    }
}

async fn fetch_owner_avatar(client: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    const MAX_AVATAR_BYTES: usize = 512 * 1024;
    let url = reqwest::Url::parse(url).ok()?;
    let host = url.host_str()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !(host == "googleusercontent.com" || host.ends_with(".googleusercontent.com"))
    {
        return None;
    }
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > MAX_AVATAR_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_AVATAR_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[cfg(test)]
#[path = "explorer_collaboration_tests.rs"]
mod tests;

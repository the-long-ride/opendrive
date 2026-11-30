//! Thin Drive v3 HTTP client: paging, changes, range/resumable, backoff.

mod client;
mod collaboration;
mod inspector;
mod retry;
mod token;
mod transfer;
mod transfer_meter;
mod trash;
mod types;
mod uploads;

pub use client::DriveClient;
pub use collaboration::{
    DriveFileDetails, DrivePerson, FileCapabilities, Revision, RevisionPage, ShareRole,
};
pub use inspector::{ActivityError, DriveActivity, PreviewKind};
pub use retry::with_backoff;
pub use token::{TokenFuture, TokenRefresher};
pub use transfer_meter::{TransferMeter, TransferRates};
pub use trash::{RestoreStatus, TrashPage};
pub use types::{
    is_native_google_doc, About, Change, ChangeList, DriveError, DriveFile, FileJson, FileList,
    Result, SharedDrive, SharedDriveList,
};

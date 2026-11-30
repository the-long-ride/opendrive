//! Background OAuth loopback + PKCE and Service Account JWT authentication runners.

mod activity;
mod browser;
use browser::run_browser_oauth;
mod complete;
mod endpoints;

pub(crate) use activity::start_activity_authorization;
pub use endpoints::{AuthEndpoints, BrowserOpener, ItemLauncher, MultiFilePicker, VaultFilePicker};

use crate::design::formatters::ConnectAuthMode;
use crate::runtime::bridge::{AppStateResponse, Bridge};
use eframe::egui;
use opendrive_auth::{ServiceAccountKey, DEFAULT_TOKEN_URI};
use std::future::Future;
use std::sync::mpsc;
use tokio::sync::oneshot;
use uuid::Uuid;

pub(crate) const GOOGLE_DRIVE_API_BASE: &str = "https://www.googleapis.com/drive/v3";
pub(crate) const GOOGLE_DRIVE_UPLOAD_BASE: &str = "https://www.googleapis.com/upload/drive/v3";

#[derive(Debug, Clone)]
pub struct OAuthStartParams {
    pub target_account_id: Option<Uuid>,
    pub client_id: String,
    pub client_secret: String,
    pub nickname: String,
    pub folder_name: String,
    pub read_only: bool,
    pub open_browser: bool,
    pub copy_link: bool,
}

#[derive(Debug, Clone)]
pub struct ServiceAccountParams {
    pub target_account_id: Option<Uuid>,
    pub json_or_path: String,
    pub nickname: String,
    pub folder_name: String,
    pub read_only: bool,
}

#[derive(Debug, Clone)]
pub enum AuthEvent {
    BrowserReady {
        auth_url: String,
        copy_to_clipboard: bool,
    },
    BrowserOpenWarning(String),
    Completed {
        state: Box<AppStateResponse>,
        message: String,
    },
    Failed(String),
}

pub struct AuthSession {
    pub mode: ConnectAuthMode,
    pub target_account: Option<Uuid>,
    pub auth_url: Option<String>,
    rx: mpsc::Receiver<AuthEvent>,
    cancel_tx: Option<oneshot::Sender<()>>,
    finished: bool,
    pub(crate) activity_upgrade: bool,
}

impl AuthSession {
    pub fn try_recv(&mut self) -> Option<AuthEvent> {
        match self.rx.try_recv() {
            Ok(ev) => {
                if matches!(ev, AuthEvent::Completed { .. } | AuthEvent::Failed(_)) {
                    self.finished = true;
                }
                Some(ev)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                if self.finished {
                    None
                } else {
                    self.finished = true;
                    Some(AuthEvent::Failed(
                        "Authentication session ended unexpectedly.".into(),
                    ))
                }
            }
        }
    }

    pub fn cancel(&mut self) {
        self.finished = true;
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
    }
}

fn notify(tx: &mpsc::Sender<AuthEvent>, event: AuthEvent, repaint_ctx: &Option<egui::Context>) {
    let _ = tx.send(event);
    if let Some(ctx) = repaint_ctx {
        ctx.request_repaint();
    }
}

fn spawn_auth_worker<F, Fut>(
    mode: ConnectAuthMode,
    target_account: Option<Uuid>,
    repaint_ctx: Option<egui::Context>,
    work: F,
) -> AuthSession
where
    F: FnOnce(mpsc::Sender<AuthEvent>, Option<egui::Context>, oneshot::Receiver<()>) -> Fut
        + Send
        + 'static,
    Fut: Future<Output = Result<Option<(AppStateResponse, String)>, String>>,
{
    let (tx, rx) = mpsc::channel();
    let (cancel_tx, cancel_rx) = oneshot::channel();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                notify(&tx, AuthEvent::Failed(e.to_string()), &repaint_ctx);
                return;
            }
        };
        match rt.block_on(work(tx.clone(), repaint_ctx.clone(), cancel_rx)) {
            Ok(Some((state, message))) => {
                notify(
                    &tx,
                    AuthEvent::Completed {
                        state: Box::new(state),
                        message,
                    },
                    &repaint_ctx,
                );
            }
            Ok(None) => {}
            Err(err) => notify(&tx, AuthEvent::Failed(err), &repaint_ctx),
        }
    });
    AuthSession {
        mode,
        target_account,
        auth_url: None,
        rx,
        cancel_tx: Some(cancel_tx),
        finished: false,
        activity_upgrade: false,
    }
}

async fn run_service_account(
    bridge: Bridge,
    endpoints: AuthEndpoints,
    params: ServiceAccountParams,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<Option<(AppStateResponse, String)>, String> {
    let (mut key, raw_json) =
        ServiceAccountKey::from_json_or_path(&params.json_or_path).map_err(|e| e.to_string())?;
    if key.token_uri == DEFAULT_TOKEN_URI {
        key.token_uri = endpoints.token_url.clone();
    }
    let activity = params.target_account_id.is_some_and(|id| {
        bridge.with_controller(|ctrl| ctrl.settings.explorer_activity_accounts.contains(&id))
    });
    let access = tokio::select! {
        _ = &mut cancel_rx => return Ok(None),
        res = key.fetch_access_token_with_activity(params.read_only, activity) => res.map_err(|e| e.to_string())?,
    };
    let drive = endpoints.drive_client(access);
    let about = tokio::select! {
        _ = &mut cancel_rx => return Ok(None),
        res = drive.about() => res.map_err(|e| e.to_string())?,
    };
    let (acct_id, root_id, message) = bridge
        .complete_service_account(&params, &raw_json, &about, drive)
        .await?;
    let _ = bridge.engine().hydrate_folder(acct_id, root_id).await;
    Ok(Some((bridge.state_snapshot(), message)))
}

pub fn start_browser_oauth(
    bridge: Bridge,
    endpoints: AuthEndpoints,
    params: OAuthStartParams,
    repaint_ctx: Option<egui::Context>,
) -> AuthSession {
    spawn_auth_worker(
        ConnectAuthMode::BrowserOAuth,
        params.target_account_id,
        repaint_ctx,
        move |tx, ctx, cancel| run_browser_oauth(bridge, endpoints, params, tx, ctx, cancel, false),
    )
}

pub fn start_service_account_auth(
    bridge: Bridge,
    endpoints: AuthEndpoints,
    params: ServiceAccountParams,
    repaint_ctx: Option<egui::Context>,
) -> AuthSession {
    spawn_auth_worker(
        ConnectAuthMode::ServiceAccount,
        params.target_account_id,
        repaint_ctx,
        move |_, _, cancel| run_service_account(bridge, endpoints, params, cancel),
    )
}

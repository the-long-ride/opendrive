//! OAuth loopback exchange for sign-in and optional Drive Activity consent.

use super::{notify, AppStateResponse, AuthEndpoints, AuthEvent, Bridge, OAuthStartParams};
use eframe::egui;
use opendrive_auth::{bind_loopback, generate_pkce, random_state, wait_for_redirect, AuthClient};
use std::sync::mpsc;
use tokio::sync::oneshot;

pub(super) async fn run_browser_oauth(
    bridge: Bridge,
    endpoints: AuthEndpoints,
    params: OAuthStartParams,
    tx: mpsc::Sender<AuthEvent>,
    repaint_ctx: Option<egui::Context>,
    mut cancel_rx: oneshot::Receiver<()>,
    activity_upgrade: bool,
) -> Result<Option<(AppStateResponse, String)>, String> {
    let pkce = generate_pkce().map_err(|e| e.to_string())?;
    let state = random_state();
    let (listener, redirect_uri, _) = bind_loopback().await.map_err(|e| e.to_string())?;
    let auth = AuthClient::with_endpoints(
        params.client_id.trim().to_string(),
        params.client_secret.trim().to_string(),
        &endpoints.auth_url,
        &endpoints.token_url,
    );
    let request_activity = activity_upgrade
        || params.target_account_id.is_some_and(|id| {
            bridge.with_controller(|ctrl| ctrl.settings.explorer_activity_accounts.contains(&id))
        });
    let auth_url = auth.authorization_url_with_activity(
        &redirect_uri,
        &pkce.challenge,
        &state,
        params.read_only,
        request_activity,
    );
    notify(
        &tx,
        AuthEvent::BrowserReady {
            auth_url: auth_url.clone(),
            copy_to_clipboard: params.copy_link,
        },
        &repaint_ctx,
    );
    if params.open_browser {
        if let Err(err) = (endpoints.browser_opener)(&auth_url) {
            notify(&tx, AuthEvent::BrowserOpenWarning(err), &repaint_ctx);
        }
    }
    let redirect = tokio::select! {
        _ = &mut cancel_rx => return Ok(None),
        res = wait_for_redirect(listener, &state, endpoints.redirect_timeout_secs) => {
            res.map_err(|e| e.to_string())?
        }
    };
    let grant = tokio::select! {
        _ = &mut cancel_rx => return Ok(None),
        res = auth.exchange_code_grant(&redirect.code, &pkce.verifier, &redirect_uri) => {
            res.map_err(|e| e.to_string())?
        }
    };
    let granted_activity = grant.includes_activity();
    if activity_upgrade && !(granted_activity && grant.includes_drive_access(params.read_only)) {
        return Err("Google did not grant both Drive and Drive Activity access.".into());
    }
    let drive = endpoints.drive_client(grant.access_token);
    let about = tokio::select! {
        _ = &mut cancel_rx => return Ok(None),
        res = drive.about() => res.map_err(|e| e.to_string())?,
    };
    if activity_upgrade {
        let id = params
            .target_account_id
            .ok_or("No account selected for activity")?;
        return bridge
            .complete_activity_upgrade(id, &params, &grant.refresh_token, about, drive)
            .map(Some);
    }
    let (acct_id, root_id, message) = bridge
        .complete_oauth_account(&params, &grant.refresh_token, &about, drive)
        .await?;
    if request_activity && !granted_activity {
        bridge.set_activity_enabled(acct_id, false)?;
    }
    let _ = bridge.engine().hydrate_folder(acct_id, root_id).await;
    Ok(Some((bridge.state_snapshot(), message)))
}

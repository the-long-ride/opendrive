//! Account-bound upgrades for optional Drive Activity permission.

use super::{
    run_browser_oauth, spawn_auth_worker, AppStateResponse, AuthEndpoints, AuthSession, Bridge,
    ConnectAuthMode, OAuthStartParams,
};
use opendrive_auth::{ServiceAccountKey, DEFAULT_TOKEN_URI};
use opendrive_core::{save_settings, Account, AppCommand};
use opendrive_drive::{About, DriveClient};
use uuid::Uuid;

pub(crate) fn start_activity_authorization(
    bridge: Bridge,
    endpoints: AuthEndpoints,
    account: Account,
    repaint: Option<eframe::egui::Context>,
) -> Result<AuthSession, String> {
    let account_id = account.id;
    let mut session = if account.credential_set_id.is_nil() {
        let raw = bridge
            .load_service_account_json(account_id)
            .ok_or("Reconnect the service account before enabling activity.")?;
        spawn_auth_worker(
            ConnectAuthMode::ServiceAccount,
            Some(account_id),
            repaint,
            move |_, _, mut cancel| async move {
                let mut key = ServiceAccountKey::from_json_str(&raw).map_err(|e| e.to_string())?;
                if key.token_uri == DEFAULT_TOKEN_URI {
                    key.token_uri = endpoints.token_url.clone();
                }
                let access = tokio::select! {
                    _ = &mut cancel => return Ok(None),
                    token = key.fetch_access_token_with_activity(account.read_only, true) => token.map_err(|error| error.to_string())?,
                };
                let client = endpoints.drive_client(access);
                let about = tokio::select! {
                    _ = &mut cancel => return Ok(None),
                    info = client.about() => info.map_err(|e| e.to_string())?,
                };
                bridge
                    .install_activity_grant(account.id, account.read_only, about, None, client)
                    .map(Some)
            },
        )
    } else {
        let (client_id, client_secret) = bridge.credentials_for_account(Some(account_id));
        if client_id.trim().is_empty() || client_secret.trim().is_empty() {
            return Err("Reconnect the Google account before enabling activity.".into());
        }
        let params = OAuthStartParams {
            target_account_id: Some(account_id),
            nickname: account.nickname,
            folder_name: account.folder_name,
            read_only: account.read_only,
            client_id,
            client_secret,
            open_browser: true,
            copy_link: false,
        };
        spawn_auth_worker(
            ConnectAuthMode::BrowserOAuth,
            Some(account_id),
            repaint,
            move |tx, ctx, cancel| {
                run_browser_oauth(bridge, endpoints, params, tx, ctx, cancel, true)
            },
        )
    };
    session.activity_upgrade = true;
    Ok(session)
}

impl Bridge {
    pub(super) fn complete_activity_upgrade(
        &self,
        id: Uuid,
        params: &OAuthStartParams,
        refresh_token: &str,
        about: About,
        drive: DriveClient,
    ) -> Result<(AppStateResponse, String), String> {
        self.install_activity_grant(
            id,
            params.read_only,
            about,
            Some((params, refresh_token)),
            drive,
        )
    }

    fn install_activity_grant(
        &self,
        id: Uuid,
        read_only: bool,
        about: About,
        oauth: Option<(&OAuthStartParams, &str)>,
        drive: DriveClient,
    ) -> Result<(AppStateResponse, String), String> {
        let _update = self
            .settings_update_lock
            .lock()
            .expect("settings update lock");
        let mut ctrl = self.ctrl.lock().expect("controller lock");
        let account = ctrl
            .accounts
            .get_account(id)
            .map_err(|_| "Account not found")?;
        if account.read_only != read_only
            || about.email.is_empty()
            || !account.email.eq_ignore_ascii_case(&about.email)
        {
            return Err("Use the same connected Google account to enable Drive Activity.".into());
        }
        let prior_refresh = if let Some((params, refresh_token)) = oauth {
            let credential = ctrl
                .accounts
                .get_credential(account.credential_set_id)
                .map_err(|_| "Account credentials changed. Reconnect the account and try again.")?;
            if credential.client_id != params.client_id {
                return Err(
                    "OAuth credentials changed while authorizing Drive Activity. Try again.".into(),
                );
            }
            let prior = self
                .secrets
                .load_refresh_token(id)
                .map_err(|e| e.to_string())?;
            self.secrets
                .store_refresh_token(id, refresh_token)
                .map_err(|e| e.to_string())?;
            prior
        } else {
            if !account.credential_set_id.is_nil() {
                return Err("The account is no longer connected as a service account.".into());
            }
            None
        };
        let mut settings = ctrl.settings.clone();
        settings.explorer_activity_accounts.insert(id);
        if let Some(dir) = &self.config_dir {
            if let Err(error) = save_settings(dir, &settings) {
                if oauth.is_some() {
                    let restore = match prior_refresh {
                        Some(prior) => self.secrets.store_refresh_token(id, &prior),
                        None => self.secrets.delete_refresh_token(id),
                    };
                    if restore.is_err() {
                        return Err(format!("Could not save Drive Activity settings or restore the previous refresh token: {error}"));
                    }
                }
                return Err(error.to_string());
            }
        }
        let drive = crate::runtime::mount_manager::token_refresh::attach_account_refresher(
            drive,
            id,
            &self.ctrl,
            &self.secrets,
            self.mounts.token_url_override(),
        );
        self.engine.set_drive_client(id, drive);
        ctrl.handle(AppCommand::UpdateSettings(settings));
        drop(ctrl);
        Ok((self.state_snapshot(), "Drive Activity enabled".into()))
    }

    pub(super) fn set_activity_enabled(&self, id: Uuid, enabled: bool) -> Result<(), String> {
        self.modify_settings(
            |settings| {
                if enabled {
                    settings.explorer_activity_accounts.insert(id);
                } else {
                    settings.explorer_activity_accounts.remove(&id);
                }
            },
            |_| Ok(()),
        )
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ui::build_bridge_in_dirs;
    use opendrive_core::{AccountStatus, AppController, CredentialSet, Settings};

    #[test]
    fn activity_grant_preserves_original_account_and_token_on_failed_validation_or_save() {
        let dir = std::env::temp_dir().join(format!("od-activity-grant-{}", Uuid::new_v4()));
        let settings_is_directory = dir.join("settings.json");
        std::fs::create_dir_all(&settings_is_directory).unwrap();
        let mut ctrl = AppController::new(Settings::default());
        let id = Uuid::new_v4();
        let credential_id = Uuid::new_v4();
        ctrl.accounts.add_credential(CredentialSet {
            id: credential_id,
            client_id: "test-client".into(),
            label: "OAuth".into(),
        });
        ctrl.accounts.add_account(Account {
            id,
            credential_set_id: credential_id,
            read_only: true,
            enabled: true,
            status: AccountStatus::Connected,
            nickname: "Test".into(),
            folder_name: "Test".into(),
            email: "authorized@example.test".into(),
            storage_used: 0,
            storage_quota: 0,
            avatar_url: None,
        });
        let bridge = build_bridge_in_dirs(ctrl, Some(dir.clone()), None).unwrap();
        bridge
            .secrets
            .store_refresh_token(id, "original-refresh")
            .unwrap();
        bridge
            .engine
            .set_drive_client(id, DriveClient::new("original-access".into()));
        let params = OAuthStartParams {
            target_account_id: Some(id),
            client_id: "test-client".into(),
            client_secret: "secret".into(),
            nickname: "Test".into(),
            folder_name: "Test".into(),
            read_only: true,
            open_browser: false,
            copy_link: false,
        };
        let about = |email: &str| About {
            email: email.into(),
            display_name: "Test".into(),
            photo_url: None,
            storage_used: 0,
            storage_quota: 0,
        };
        let grant = |email| {
            bridge.complete_activity_upgrade(
                id,
                &params,
                "replacement-refresh",
                about(email),
                DriveClient::new("replacement-access".into()),
            )
        };
        assert!(grant("different@example.test")
            .unwrap_err()
            .contains("same connected"));
        let mut stale_params = params.clone();
        stale_params.client_id = "old-client".into();
        assert!(bridge
            .complete_activity_upgrade(
                id,
                &stale_params,
                "replacement-refresh",
                about("authorized@example.test"),
                DriveClient::new("replacement-access".into()),
            )
            .unwrap_err()
            .contains("OAuth credentials changed"));
        assert!(grant("authorized@example.test").is_err());
        assert_eq!(
            bridge.secrets.load_refresh_token(id).unwrap().as_deref(),
            Some("original-refresh"),
        );
        assert!(!bridge
            .state_snapshot()
            .settings
            .explorer_activity_accounts
            .contains(&id));
        assert_eq!(
            bridge.engine.drive_client_for(id).unwrap().access_token(),
            "original-access"
        );
        bridge.secrets.delete_refresh_token(id).unwrap();
        assert!(grant("authorized@example.test").is_err());
        assert_eq!(bridge.secrets.load_refresh_token(id).unwrap(), None);
        assert!(!bridge
            .state_snapshot()
            .settings
            .explorer_activity_accounts
            .contains(&id));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

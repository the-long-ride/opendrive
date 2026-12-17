//! Account OAuth2 / Service Account token refresh logic shared by MountManager & DriveClient.

use super::reauth_alerts::{ReauthAlerts, SESSION_EXPIRED};
use super::MountManager;
use crate::runtime::bridge_types::str_err;
use opendrive_auth::{
    AuthClient, AuthError, SecretStore, ServiceAccountKey, AUTH_URL, DEFAULT_TOKEN_URI, TOKEN_URL,
};
use opendrive_core::{Account, AccountStatus, AppController, CredentialSet};
use opendrive_drive::{DriveClient, TokenFuture, TokenRefresher};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

pub(crate) struct AccountTokenRefresher {
    account_id: Uuid,
    ctrl: Arc<Mutex<AppController>>,
    secrets: Arc<dyn SecretStore>,
    token_url_override: Option<String>,
    reauth: Arc<ReauthAlerts>,
}

impl AccountTokenRefresher {
    pub(super) fn new(
        account_id: Uuid,
        ctrl: &Arc<Mutex<AppController>>,
        secrets: &Arc<dyn SecretStore>,
        mounts: &MountManager,
    ) -> Self {
        Self {
            account_id,
            ctrl: Arc::clone(ctrl),
            secrets: Arc::clone(secrets),
            token_url_override: mounts.token_url_override().map(str::to_owned),
            reauth: Arc::clone(&mounts.reauth),
        }
    }

    pub(super) async fn fetch_fresh_access_token(
        &self,
        acct: &Account,
        creds: &[CredentialSet],
        activity: bool,
    ) -> Result<Option<String>, String> {
        if acct.status == AccountStatus::NeedsReauth {
            return Err(SESSION_EXPIRED.into());
        }
        let token_url_override = self.token_url_override.as_deref();
        let token_url = token_url_override.unwrap_or(TOKEN_URL);
        if let Some(rt_tok) = self
            .secrets
            .load_refresh_token(acct.id)
            .map_err(str_err)?
            .filter(|s| !s.trim().is_empty())
        {
            let cred = creds
                .iter()
                .find(|c| c.id == acct.credential_set_id)
                .ok_or_else(|| "missing OAuth credential set".to_string())?;
            let client_secret = self
                .secrets
                .load_client_secret(cred.id)
                .map_err(str_err)?
                .unwrap_or_default();
            let auth = AuthClient::with_endpoints(
                cred.client_id.clone(),
                client_secret,
                AUTH_URL,
                token_url,
            );
            return match auth.refresh(&rt_tok).await {
                Ok(token) => Ok(Some(token)),
                Err(AuthError::InvalidGrant) => {
                    self.reauth
                        .invalid_grant(&self.ctrl, self.secrets.as_ref(), acct, &rt_tok);
                    Err(SESSION_EXPIRED.into())
                }
                // Do not turn HTTP/transport failures into a relogin or
                // include a remote token endpoint's error body in UI/logs.
                Err(_) => Err("Could not refresh Google Drive access. Try again.".into()),
            };
        }
        if let Some(sa_json) = self
            .secrets
            .load_service_account_json(acct.id)
            .map_err(str_err)?
            .filter(|s| !s.trim().is_empty())
        {
            let mut key = ServiceAccountKey::from_json_str(&sa_json).map_err(str_err)?;
            if let Some(url) = token_url_override {
                if key.token_uri == DEFAULT_TOKEN_URI {
                    key.token_uri = url.to_string();
                }
            }
            return key
                .fetch_access_token_with_activity(acct.read_only, activity)
                .await
                .map(Some)
                .map_err(|_| "Could not refresh service account access. Try again.".into());
        }
        Ok(None)
    }
}

impl TokenRefresher for AccountTokenRefresher {
    fn refresh_token(&self) -> TokenFuture<'_> {
        Box::pin(async move {
            let (acct, creds, activity) = {
                let g = self.ctrl.lock().expect("controller lock");
                let acct = g
                    .accounts
                    .get_account(self.account_id)
                    .map_err(|_| "account not found".to_string())?
                    .clone();
                (
                    acct,
                    g.accounts.list_credentials().to_vec(),
                    g.settings
                        .explorer_activity_accounts
                        .contains(&self.account_id),
                )
            };
            let refreshed = self
                .fetch_fresh_access_token(&acct, &creds, activity)
                .await?;
            refreshed.ok_or_else(|| {
                format!(
                    "Missing saved credentials for {} — remove and reconnect account",
                    acct.nickname
                )
            })
        })
    }
}

pub(crate) fn attach_account_refresher(
    drive: DriveClient,
    account_id: Uuid,
    ctrl: &Arc<Mutex<AppController>>,
    secrets: &Arc<dyn SecretStore>,
    mounts: &MountManager,
) -> DriveClient {
    drive.with_token_refresher(Arc::new(AccountTokenRefresher::new(
        account_id, ctrl, secrets, mounts,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendrive_auth::MemorySecretStore;

    #[tokio::test]
    async fn account_token_refresher_covers_missing_account_secrets_and_creds() {
        let (aid, cid) = (Uuid::new_v4(), Uuid::new_v4());
        let ctrl = Arc::new(Mutex::new(AppController::new(Default::default())));
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let mk = |id| AccountTokenRefresher {
            account_id: id,
            ctrl: Arc::clone(&ctrl),
            secrets: Arc::clone(&secrets),
            token_url_override: None,
            reauth: Arc::default(),
        };
        assert!(mk(aid)
            .refresh_token()
            .await
            .unwrap_err()
            .contains("account not found"));
        ctrl.lock().unwrap().accounts.add_account(Account {
            id: aid,
            nickname: "A".into(),
            email: "a@x.com".into(),
            credential_set_id: cid,
            folder_name: "A".into(),
            read_only: false,
            enabled: true,
            status: AccountStatus::Connected,
            storage_used: 0,
            storage_quota: 0,
            avatar_url: None,
        });
        assert!(mk(aid)
            .refresh_token()
            .await
            .unwrap_err()
            .contains("Missing saved credentials"));
        secrets.store_refresh_token(aid, "rt").unwrap();
        assert!(mk(aid)
            .refresh_token()
            .await
            .unwrap_err()
            .contains("missing OAuth credential set"));
    }
}

//! OAuth loopback + PKCE, Service Account JWT auth, and token store (keyring).

mod keyring;
#[cfg(windows)]
mod windows_keyring;
#[cfg(windows)]
pub use windows_keyring::remove_opendrive_credentials;
mod loopback;
mod oauth_client;
mod pkce;
mod secret_store;
mod service_account;
pub mod vault;

pub use keyring::{
    delete_refresh_token, delete_service_account_json, load_client_secret, load_refresh_token,
    load_service_account_json, store_client_secret, store_refresh_token,
    store_service_account_json, OsKeyringStore,
};
pub use loopback::{bind_loopback, wait_for_redirect, LoopbackError, RedirectParams};
pub use oauth_client::AuthClient;
pub use pkce::{generate_pkce, random_state, PkceError, PkcePair};
pub use secret_store::{MemorySecretStore, SecretStore};
pub use service_account::{parse_pkcs8_pem, ServiceAccountKey, DEFAULT_TOKEN_URI};
pub use vault::{
    decrypt_vault, encrypt_vault, validate_vault_password, EncryptedVaultFile, ExportedAccount,
    ExportedCredentialSet, VaultPayload,
};

use serde::Deserialize;
use thiserror::Error;

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DRIVE_ACTIVITY_SCOPE: &str = "https://www.googleapis.com/auth/drive.activity.readonly";

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("oauth failed: {0}")]
    OAuth(String),
    #[error("keychain: {0}")]
    Keychain(String),
    #[error("vault: {0}")]
    Vault(String),
    #[error("invalid grant")]
    InvalidGrant,
    #[error("timeout waiting for redirect")]
    Timeout,
    #[error("state mismatch")]
    StateMismatch,
    #[error(transparent)]
    Loopback(#[from] LoopbackError),
    #[error(transparent)]
    Pkce(#[from] PkceError),
}

pub type Result<T> = std::result::Result<T, AuthError>;

#[derive(Debug, Deserialize)]
pub(crate) struct TokenResponse {
    pub(crate) access_token: Option<String>,
    pub(crate) refresh_token: Option<String>,
    pub(crate) expires_in: Option<u64>,
    pub(crate) error: Option<String>,
    pub(crate) error_description: Option<String>,
    pub(crate) scope: Option<String>,
}

pub struct OAuthGrant {
    pub access_token: String,
    pub refresh_token: String,
    pub(crate) scope: Option<String>,
}

impl OAuthGrant {
    pub fn includes_activity(&self) -> bool {
        self.scope.as_deref().is_some_and(|scopes| {
            scopes
                .split_ascii_whitespace()
                .any(|scope| scope == DRIVE_ACTIVITY_SCOPE)
        })
    }

    pub fn includes_drive_access(&self, read_only: bool) -> bool {
        self.scope.as_deref().is_some_and(|scopes| {
            scopes.split_ascii_whitespace().any(|scope| {
                scope == scope_for_access(read_only)
                    || (read_only && scope == scope_for_access(false))
            })
        })
    }
}

pub(crate) fn scope_for_access(read_only: bool) -> &'static str {
    if read_only {
        "https://www.googleapis.com/auth/drive.readonly"
    } else {
        "https://www.googleapis.com/auth/drive"
    }
}

pub(crate) async fn post_token_form(
    token_url: &str,
    params: &[(&str, &str)],
) -> Result<TokenResponse> {
    let client = reqwest::Client::new();
    let resp = client
        .post(token_url)
        .timeout(std::time::Duration::from_secs(15))
        .form(params)
        .send()
        .await
        .map_err(|e| AuthError::OAuth(e.to_string()))?;
    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err(AuthError::OAuth(
            "token endpoint denied access (403)".into(),
        ));
    }
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(AuthError::OAuth(format!(
            "token endpoint temporarily unavailable ({status})"
        )));
    }
    let body: TokenResponse = resp
        .json()
        .await
        .map_err(|e| AuthError::OAuth(e.to_string()))?;
    if body.error.as_deref() == Some("invalid_grant") {
        return Err(AuthError::InvalidGrant);
    }
    if let Some(err) = body.error {
        let detail = match body.error_description {
            Some(d) if !d.trim().is_empty() => format!("{err}: {d}"),
            _ => err,
        };
        return Err(AuthError::OAuth(detail));
    }
    Ok(body)
}

/// Returns true when Google rejected the configured OAuth client credentials.
pub fn is_credential_rejection_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("invalid_client") || lower.contains("unauthorized_client")
}

#[cfg(test)]
mod tests {
    use super::is_credential_rejection_error;

    #[test]
    fn detects_oauth_client_credential_rejections_case_insensitively() {
        assert!(is_credential_rejection_error(
            "oauth failed: invalid_client: Unauthorized"
        ));
        assert!(is_credential_rejection_error("UNAUTHORIZED_CLIENT"));
        assert!(!is_credential_rejection_error("invalid_grant"));
        let c = super::AuthClient::new("cid".into(), "sec".into());
        assert!(c
            .authorization_url("http://127.0.0.1/cb", "ch", "st", true)
            .contains("drive.readonly"));
    }

    #[tokio::test]
    async fn token_exchange_and_refresh_error_paths() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bad =
            super::AuthClient::with_endpoints("c".into(), "s".into(), super::AUTH_URL, "bad-url");
        assert!(bad.refresh("rt").await.is_err());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            for body in [
                "not-json",
                r#"{"error":"denied"}"#,
                "{}",
                r#"{"access_token":"a"}"#,
                "{}",
            ] {
                let (mut s, _) = l.accept().await.unwrap();
                let mut b = [0u8; 512];
                let _ = s.read(&mut b).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(resp.as_bytes()).await;
            }
        });
        let cli = super::AuthClient::with_endpoints(
            "c".into(),
            "s".into(),
            super::AUTH_URL,
            format!("http://{addr}/tok"),
        );
        assert!(cli.refresh("rt").await.is_err());
        assert!(cli.refresh("rt").await.is_err());
        assert!(cli.exchange_code("c", "v", "u").await.is_err());
        assert!(cli.exchange_code("c", "v", "u").await.is_err());
        assert!(cli.refresh("rt").await.is_err());
        let _ = srv.await;
    }
}

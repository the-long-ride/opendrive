//! Google OAuth authorization URLs and token grants.

use crate::{
    bind_loopback, generate_pkce, post_token_form, random_state, scope_for_access,
    wait_for_redirect, AuthError, OAuthGrant, Result, AUTH_URL, DRIVE_ACTIVITY_SCOPE, TOKEN_URL,
};
use url::Url;

pub struct AuthClient {
    pub client_id: String,
    pub client_secret: String,
    auth_url: String,
    token_url: String,
}

impl AuthClient {
    pub fn new(client_id: String, client_secret: String) -> Self {
        Self::with_endpoints(client_id, client_secret, AUTH_URL, TOKEN_URL)
    }

    pub fn with_endpoints(
        client_id: String,
        client_secret: String,
        auth_url: impl Into<String>,
        token_url: impl Into<String>,
    ) -> Self {
        Self {
            client_id,
            client_secret,
            auth_url: auth_url.into(),
            token_url: token_url.into(),
        }
    }

    pub fn authorization_url(
        &self,
        redirect_uri: &str,
        challenge: &str,
        state: &str,
        read_only: bool,
    ) -> String {
        self.authorization_url_with_activity(redirect_uri, challenge, state, read_only, false)
    }

    pub fn authorization_url_with_activity(
        &self,
        redirect_uri: &str,
        challenge: &str,
        state: &str,
        read_only: bool,
        activity: bool,
    ) -> String {
        let drive_scope = scope_for_access(read_only);
        let scopes = if activity {
            format!("{drive_scope} {DRIVE_ACTIVITY_SCOPE}")
        } else {
            drive_scope.to_owned()
        };
        let mut u = Url::parse(&self.auth_url).expect("valid auth url");
        u.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &scopes)
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", state);
        u.to_string()
    }

    /// Browser flow: bind -> open browser -> wait -> exchange.
    pub async fn authorize(&self, read_only: bool) -> Result<(String, String)> {
        let pkce = generate_pkce()?;
        let state = random_state();
        let (listener, redirect_uri, _) = bind_loopback().await?;
        let auth_url = self.authorization_url(&redirect_uri, &pkce.challenge, &state, read_only);
        open::that(&auth_url).map_err(|e| AuthError::OAuth(format!("open browser: {e}")))?;
        tracing::info!(%auth_url, "opened browser for sign-in");
        let redirect = wait_for_redirect(listener, &state, 180).await?;
        self.exchange_code(&redirect.code, &pkce.verifier, &redirect_uri)
            .await
    }

    pub async fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<(String, String)> {
        let grant = self
            .exchange_code_grant(code, verifier, redirect_uri)
            .await?;
        Ok((grant.access_token, grant.refresh_token))
    }

    pub async fn exchange_code_grant(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<OAuthGrant> {
        let body = post_token_form(
            &self.token_url,
            &[
                ("code", code),
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
                ("code_verifier", verifier),
            ],
        )
        .await?;
        let access = body
            .access_token
            .ok_or_else(|| AuthError::OAuth("missing access_token".into()))?;
        let refresh = body
            .refresh_token
            .ok_or_else(|| AuthError::OAuth("no refresh_token (check prompt=consent)".into()))?;
        let _ = body.expires_in;
        Ok(OAuthGrant {
            access_token: access,
            refresh_token: refresh,
            scope: body.scope,
        })
    }

    pub async fn refresh(&self, refresh_token: &str) -> Result<String> {
        let body = post_token_form(
            &self.token_url,
            &[
                ("client_id", self.client_id.as_str()),
                ("client_secret", self.client_secret.as_str()),
                ("refresh_token", refresh_token),
                ("grant_type", "refresh_token"),
            ],
        )
        .await?;
        body.access_token
            .ok_or_else(|| AuthError::OAuth("missing access_token".into()))
    }
}

use axum::{http::header::CONTENT_TYPE, routing::post, Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;
use tokio::{net::TcpListener, task::JoinHandle};

pub async fn mock_service_account_token_server() -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new().route("/token", post(verify_service_account_claims));
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}/token"), server)
}

async fn verify_service_account_claims(
    body: String,
) -> ([(axum::http::HeaderName, &'static str); 1], &'static str) {
    let assertion = url::form_urlencoded::parse(body.as_bytes())
        .find(|(key, _)| key == "assertion")
        .expect("service account token exchange contains a JWT assertion")
        .1;
    let mut jwt_parts = assertion.split('.');
    assert!(jwt_parts.next().is_some_and(|header| !header.is_empty()));
    let payload = jwt_parts.next().unwrap();
    assert!(jwt_parts
        .next()
        .is_some_and(|signature| !signature.is_empty()));
    assert!(jwt_parts.next().is_none());
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
    let mut scopes: Vec<_> = claims["scope"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect();
    scopes.sort_unstable();
    assert_eq!(
        scopes,
        [
            "https://www.googleapis.com/auth/drive.activity.readonly",
            "https://www.googleapis.com/auth/drive.readonly",
        ]
    );
    (
        [(CONTENT_TYPE, "application/json")],
        r#"{"access_token":"service-account-activity","expires_in":3600}"#,
    )
}

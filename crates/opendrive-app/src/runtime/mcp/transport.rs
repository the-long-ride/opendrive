//! Official MCP stdio and authenticated loopback Streamable HTTP.

use super::{server::ExplorerServer, SessionGrant};
use crate::runtime::bridge::Bridge;
use crate::runtime::{cli, ui};
use anyhow::{anyhow, ensure, Context};
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use rmcp::{
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    ServiceExt,
};
use std::future::IntoFuture;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use uuid::Uuid;

pub fn run_command(args: Vec<String>) -> anyhow::Result<()> {
    let mut args = args.into_iter();
    let mut account = None;
    let mut write = false;
    let mut port = None;
    let mut desktop = false;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--account" if account.is_none() => {
                account = Some(
                    args.next()
                        .context("Provide an account UUID")?
                        .parse::<Uuid>()?,
                );
            }
            "--write" if !write => write = true,
            "--desktop" if !desktop => desktop = true,
            "--http" if port.is_none() => {
                port = Some(
                    args.next()
                        .context("Provide a loopback port")?
                        .parse::<u16>()?,
                );
            }
            _ => {
                return Err(anyhow!(
                    "Usage: opendrive mcp [--account UUID] [--write] [--http PORT [--desktop]]"
                ))
            }
        }
    }
    ensure!(!desktop || port.is_some(), "--desktop requires --http PORT");
    let grant = SessionGrant::new(account, write).map_err(|error| anyhow!(error))?;
    let http_token = port
        .map(|_| validate_http_token(std::env::var("OPENDRIVE_MCP_TOKEN")))
        .transpose()?;
    let config = opendrive_platform::config_dir()
        .map_err(|_| anyhow!("OpenDrive configuration is unavailable"))?;
    let data = opendrive_platform::data_dir()
        .map_err(|_| anyhow!("OpenDrive metadata storage is unavailable"))?;
    let controller = ui::load_controller();
    let bridge = if desktop {
        ui::build_live_bridge(controller, true)?
    } else {
        ui::build_bridge(
            controller,
            Some(config),
            Some(&data),
            Arc::new(opendrive_auth::OsKeyringStore),
            true,
        )?
    };
    start_mcp(bridge, grant, port.zip(http_token), desktop)
}

pub(super) fn start_mcp(
    bridge: Bridge,
    grant: SessionGrant,
    http: Option<(u16, String)>,
    desktop: bool,
) -> anyhow::Result<()> {
    let grant = grant.bind(&bridge).map_err(|error| anyhow!(error))?;
    let mut server = ExplorerServer::new(bridge.clone(), grant);
    if desktop {
        server = server.with_desktop_mount();
    }
    if let Some((port, token)) = http {
        let listener = bind_loopback(port)?;
        eprintln!(
            "OpenDrive MCP is listening at http://{}/mcp",
            listener.local_addr()?
        );
        if desktop {
            return run_with_desktop(
                bridge,
                server,
                listener,
                token,
                crate::shell::window::run_native_window,
            );
        }
        return cli::run_async(serve_http(listener, server, token, None));
    }
    cli::run_async(async move {
        server
            .serve(rmcp::transport::stdio())
            .await?
            .waiting()
            .await?;
        Ok(())
    })
}

pub(super) fn bind_loopback(port: u16) -> anyhow::Result<std::net::TcpListener> {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub(super) fn run_with_desktop(
    bridge: Bridge,
    server: ExplorerServer,
    listener: std::net::TcpListener,
    token: String,
    open_window: impl FnOnce(Bridge) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let keep_bridge = bridge.clone();
    let worker = std::thread::spawn(move || {
        let _keep_bridge = keep_bridge;
        cli::run_async(serve_http(listener, server, token, Some(stopped)))
    });
    let result = open_window(bridge);
    let _ = stop.send(());
    let server_result = worker
        .join()
        .map_err(|_| anyhow!("MCP service stopped unexpectedly"))?;
    result.and(server_result)
}

pub(super) fn validate_http_token(
    token: Result<String, std::env::VarError>,
) -> anyhow::Result<String> {
    let token = token.context("Set OPENDRIVE_MCP_TOKEN for HTTP")?;
    ensure!(
        token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic()),
        "Use a bearer token of at least 32 visible ASCII characters"
    );
    Ok(token)
}

pub(super) async fn serve_http(
    listener: std::net::TcpListener,
    server: ExplorerServer,
    token: String,
    stopped: Option<tokio::sync::oneshot::Receiver<()>>,
) -> anyhow::Result<()> {
    let port = listener.local_addr()?.port();
    let service = axum::serve(
        TcpListener::from_std(listener)?,
        http_router(server, port, token),
    );
    if let Some(stopped) = stopped {
        tokio::select! {
            result = service.into_future() => result?,
            _ = stopped => {}
        }
    } else {
        service.await?;
    }
    Ok(())
}

pub(super) fn http_router(server: ExplorerServer, port: u16, token: String) -> Router {
    let auth = Arc::new(HttpAccess {
        authorization: format!("Bearer {token}"),
        origins: [
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
        ],
    });
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_allowed_origins(auth.origins.clone())
            .with_max_request_body_bytes(64 * 1024),
    );
    Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(auth, authorize_http))
}

struct HttpAccess {
    authorization: String,
    origins: [String; 2],
}

async fn authorize_http(
    State(access): State<Arc<HttpAccess>>,
    request: Request,
    next: Next,
) -> Response {
    if !request
        .headers()
        .get_all(header::ORIGIN)
        .iter()
        .all(|value| {
            access
                .origins
                .iter()
                .any(|origin| value.as_bytes() == origin.as_bytes())
        })
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut credentials = request.headers().get_all(header::AUTHORIZATION).iter();
    let valid = credentials
        .next()
        .is_some_and(|value| bool::from(value.as_bytes().ct_eq(access.authorization.as_bytes())))
        && credentials.next().is_none();
    if !valid {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))],
        )
            .into_response();
    }
    next.run(request).await
}

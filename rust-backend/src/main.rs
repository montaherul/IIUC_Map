mod auth;
mod config;
mod db;
mod error;
mod middleware;
mod ratelimit;
mod routes;
mod services;
mod sockets;
mod state;
mod tiles;
mod validation;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{Method, StatusCode, Uri},
    middleware::{from_fn, from_fn_with_state, Next},
    response::{IntoResponse, Response},
    Router,
};
use socketioxide::SocketIo;
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use tracing::{error, info};

use crate::config::Config;
use crate::db::{connect_pools, run_migrations};
use crate::error::no_route;
use crate::middleware::{cors_layer, options_204, security_headers, serve_socket_client};
use crate::state::AppState;

async fn api_404(method: Method, uri: Uri) -> Response {
    let path = uri.path();
    if path.starts_with("/api") {
        return no_route(method.as_str(), path).into_response();
    }
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

/// Port of Node's `csrfGuard` (src/middleware/auth.js): mutating /api
/// requests must send `X-Requested-With: fetch` (the frontend always does),
/// except login and NODE_ENV=test. Safe methods and non-API paths pass.
async fn csrf_guard(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let method = req.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let path = req.uri().path().to_string();
    if !path.starts_with("/api") || path == "/api/v1/auth/login" || state.config.node_env == "test" {
        return next.run(req).await;
    }
    let ok = req
        .headers()
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == "fetch")
        .unwrap_or(false);
    if ok {
        next.run(req).await
    } else {
        crate::error::ApiError::csrf().into_response()
    }
}

async fn rate_limit_dispatch(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    if path.starts_with("/api/v1/auth/login") || path.starts_with("/api/v1/auth/register") {
        return ratelimit::auth_limit(State(state), req, next).await;
    }
    if path.starts_with("/api") {
        return ratelimit::api_limit(State(state), req, next).await;
    }
    next.run(req).await
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "iiuc_map_server=info,tower_http=info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str());

    let config = Arc::new(Config::load()?);
    info!("Starting {} ({})", config.app_name, config.node_env);

    let (db, session_db) = connect_pools(&config).await?;

    let (events_tx, _events_rx) = tokio::sync::broadcast::channel(1024);
    let state = Arc::new(AppState {
        config: config.clone(),
        db,
        session_db,
        io: Arc::new(std::sync::OnceLock::new()),
        events: events_tx.clone(),
    });

    run_migrations(&state).await?;

    match cmd {
        Some("migrate") => {
            info!("Migrations complete");
            return Ok(());
        }
        Some("seed-campus") => {
            db::seed_campus(&state).await?;
            info!("Campus seed complete");
            return Ok(());
        }
        _ => {}
    }
    info!("Database migrations complete");

    // Build Socket.IO layer/handle.
    let (io_layer, io) = sockets::build_layer(state.clone());
    // Store io in state for any code that needs it.
    let _ = state.io.set(io.clone());

    // Register socket handlers and bridges.
    sockets::register_handlers(&io, state.clone());
    sockets::spawn_event_bridge(io.clone(), state.events.subscribe());

    // Stale sweep task.
    {
        let sweep_state = state.clone();
        let sweep_io = io.clone();
        tokio::spawn(async move {
            sockets::run_sweep(sweep_state, sweep_io).await;
        });
    }

    let public_dir = state.config.root.join("public");
    let cors = cors_layer(&state.config);

    let app: Router = routes::router(state.clone())
        .fallback_service(
            ServeDir::new(public_dir).not_found_service(Router::new().fallback(api_404)),
        )
        .layer(io_layer)
        .layer(from_fn_with_state(state.clone(), rate_limit_dispatch))
        .layer(from_fn_with_state(state.clone(), csrf_guard))
        .layer(from_fn_with_state(state.clone(), auth::load_user_middleware))
        .layer(from_fn(options_204))
        .layer(from_fn(security_headers))
        .layer(cors)
        .layer(from_fn(serve_socket_client));

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], config.port)));
    let listener = TcpListener::bind(addr).await?;
    info!(
        "IIUC Live Campus Map listening on http://{}",
        listener.local_addr()?
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("Shutdown signal received");
}

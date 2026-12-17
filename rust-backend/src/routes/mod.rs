//! API and page router assembly.

pub mod admin;
pub mod audit;
pub mod auth;
pub mod campus;
pub mod categories;
pub mod health;
pub mod locations;
pub mod map;
pub mod markers;
pub mod notices;
pub mod pages;
pub mod public_config;

use std::sync::Arc;

use axum::Router;

use crate::state::AppState;

/// Merge every module router under the same prefixes as `src/server.js`.
pub fn router(state: Arc<AppState>) -> Router {
    let api_v1 = Router::new()
        .merge(health::router(state.clone()))
        .merge(public_config::router(state.clone()));

    Router::new()
        .nest("/api/v1", api_v1)
        .nest("/api/v1/auth", auth::router(state.clone()))
        .nest("/api/v1/campus", campus::router(state.clone()))
        .nest("/api/v1/categories", categories::router(state.clone()))
        .nest("/api/v1/markers", markers::router(state.clone()))
        .nest("/api/v1/location", locations::router(state.clone()))
        .nest("/api/v1/notices", notices::router(state.clone()))
        .nest("/api/v1/admin", admin::router(state.clone()))
        .nest("/api/v1/audit", audit::router(state.clone()))
        .nest("/api/v1/map", map::router(state.clone()))
        .merge(pages::router(state))
}

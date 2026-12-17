//! HTML page navigations, ported from `src/server.js` lines 140-159.
//!
//! Static assets (`/js/*`, `/css/*`, `/vendor/*`, `/pages/*`) are deliberately
//! not defined here; `main.rs` adds a `ServeDir` fallback for `public/`.

use std::sync::Arc;

use axum::{
    extract::{Path, Request, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};

use crate::{auth::CurrentUser, state::AppState};

const ADMIN_PAGES: &[&str] = &[
    "dashboard",
    "users",
    "campus",
    "markers",
    "categories",
    "locations",
    "logs",
    "settings",
    "system-health",
    "notices",
];

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index_page))
        .route("/login", get(login_page))
        .route("/register", get(register_page))
        .route("/map", get(map_page))
        .route("/map3d", get(map3d_page))
        .route("/explore", get(map3d_page))
        .route("/dashboard", get(dashboard_page))
        .route("/live-location", get(live_location_page))
        .route("/profile", get(profile_page))
        .route("/settings", get(settings_page))
        .route("/admin/{page}", get(admin_subpage))
        .with_state(state)
}

/// Port of `pageRequireAuth` / `pageRequireAdmin`. Sessions are attached to
/// request extensions by `crate::auth::load_user_middleware`; until that
/// middleware is installed, every guarded page redirects to `/login`.
fn page_guard(req: &Request, require_admin: bool) -> Option<Response> {
    match req.extensions().get::<CurrentUser>() {
        None => Some(redirect_302("/login?reason=session")),
        Some(user) if require_admin && user.role != "admin" => Some(redirect_302("/map")),
        Some(_) => None,
    }
}

/// `Html<String>` sets `Content-Type: text/html; charset=utf-8`, as `sendFile`
/// does in Express.
async fn serve(state: &Arc<AppState>, file: &str) -> Response {
    let path = state.config.root.join("public").join("pages").join(file);
    match tokio::fs::read_to_string(&path).await {
        Ok(html) => Html(html).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, format!("Not found: {file}")).into_response(),
    }
}

async fn index_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "index.html").await
}

async fn login_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "login.html").await
}

fn redirect_302(location: &str) -> Response {
    (StatusCode::FOUND, [(axum::http::header::LOCATION, location.to_string())]).into_response()
}

async fn register_page(State(state): State<Arc<AppState>>) -> Response {
    if !state.config.registration_enabled {
        return redirect_302("/login?registration=disabled");
    }
    serve(&state, "register.html").await
}

async fn map_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "map.html").await
}

async fn dashboard_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "dashboard.html").await
}

async fn live_location_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "live-location.html").await
}

async fn profile_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "profile.html").await
}

async fn settings_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "settings.html").await
}

async fn map3d_page(State(state): State<Arc<AppState>>) -> Response {
    serve(&state, "map3d.html").await
}

async fn admin_subpage(
    State(state): State<Arc<AppState>>,
    Path(page): Path<String>,
    req: Request,
) -> Response {
    if let Some(redirect) = page_guard(&req, true) {
        return redirect;
    }
    if !ADMIN_PAGES.contains(&page.as_str()) {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
    let file = format!("admin/{page}.html");
    serve(&state, &file).await
}

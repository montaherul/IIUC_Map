//! `GET /health` — port of the health route mounted at `/api/v1`.

use std::sync::Arc;

use axum::{extract::State, routing::get, Json, Router};
use serde_json::{json, Value};

use crate::{error::ok, state::AppState};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new().route("/health", get(health)).with_state(state)
}

async fn health(State(_state): State<Arc<AppState>>) -> Json<Value> {
    ok(json!({
        "status": "up",
        "service": "iiuc-live-campus-map",
        "time": crate::auth::now_iso(),
    }))
}

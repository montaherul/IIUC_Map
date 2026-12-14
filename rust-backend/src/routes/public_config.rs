//! `GET /config/public` — mounted at `/api/v1/config/public` by `main.rs`.

use std::sync::Arc;

use axum::{extract::State, routing::get, Json, Router};
use serde_json::{json, Map, Value};

use crate::{error::ok, state::AppState};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/config/public", get(public_config))
        .with_state(state)
}

async fn public_config(State(state): State<Arc<AppState>>) -> Json<Value> {
    // `serde_json` is built with `preserve_order`, so this Map keeps the exact
    // feature order used by `src/server.js`.
    let mut features = Map::new();
    features.insert("publicMapPreview".to_string(), json!(true));
    features.insert("registrationApproval".to_string(), json!(true));
    features.insert("selectedAudience".to_string(), json!(true));
    features.insert("pauseResume".to_string(), json!(true));
    features.insert("staleAfterMs".to_string(), json!(60_000));
    features.insert("map3d".to_string(), json!(true));
    features.insert("mapSearch".to_string(), json!(true));

    ok(json!({
        "appName": state.config.app_name,
        "registrationEnabled": state.config.registration_enabled,
        "features": Value::Object(features),
        "tiles": state.config.tiles.to_public(),
    }))
}

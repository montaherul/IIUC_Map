//! Location sharing REST endpoints, ported from `src/modules/locations/{routes,service}.js`.
//!
//! Mounted at `/api/v1/location` by `crate::routes::router`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    extract::State,
    http::Extensions,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    auth::require_auth,
    error::{ok, ApiResult},
    state::AppState,
    validation,
};

#[path = "../services/locations.rs"]
mod svc;

const UPDATE_THROTTLE_MS: u128 = 1000;

fn throttle_map() -> &'static Mutex<HashMap<i64, u128>> {
    static MAP: OnceLock<Mutex<HashMap<i64, u128>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn clear_throttle(user_id: i64) {
    if let Ok(mut map) = throttle_map().lock() {
        map.remove(&user_id);
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/status", get(status))
        .route("/prefs", get(get_prefs).post(set_prefs))
        .route("/audience-candidates", get(audience_candidates))
        .route("/update", post(update))
        .route("/pause", post(pause))
        .route("/resume", post(resume))
        .route("/stop", post(stop))
        .route("/visible", get(visible))
        .with_state(state)
}

async fn status(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let data = svc::get_status(&state.db, user.id).await?;
    Ok(ok(data))
}

async fn get_prefs(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let prefs = svc::get_prefs(&state.db, user.id).await?;
    Ok(ok(json!({ "prefs": prefs })))
}

async fn audience_candidates(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let items = svc::list_audience_candidates(&state.db, user.id).await?;
    Ok(ok(json!({ "items": items })))
}

async fn set_prefs(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let prefs = svc::set_prefs(&state.db, user.id, &body).await?;
    let is_sharing = prefs.get("is_sharing").and_then(|v| v.as_bool()).unwrap_or(false);
    if !is_sharing {
        svc::emit_location_removed(&state, user.id, Some("stopped"));
    }
    Ok(ok(json!({ "prefs": prefs })))
}

async fn update(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let now = now_ms();
    let previous = throttle_map()
        .lock()
        .ok()
        .and_then(|m| m.get(&user.id).copied())
        .unwrap_or(0);
    if now.saturating_sub(previous) < UPDATE_THROTTLE_MS {
        let retry_after = UPDATE_THROTTLE_MS - now.saturating_sub(previous);
        return Ok(ok(json!({ "throttled": true, "retryAfterMs": retry_after })));
    }

    let lat = validation::validate_latitude(body.get("latitude").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| crate::error::ApiError::validation("latitude is required"))?;
    let lng = validation::validate_longitude(body.get("longitude").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| crate::error::ApiError::validation("longitude is required"))?;
    let accuracy = validation::validate_accuracy(body.get("accuracy").unwrap_or(&Value::Null))?;

    let loc = match svc::upsert_live(&state.db, user.id, lat, lng, accuracy).await {
        Ok(loc) => loc,
        Err(e) => {
            if e.code == "EXPIRED" || e.code == "NOT_SHARING" || e.code == "PAUSED" {
                let reason = e.code.to_lowercase();
                svc::emit_location_removed(&state, user.id, Some(&reason));
            }
            return Err(e);
        }
    };

    if let Ok(mut map) = throttle_map().lock() {
        map.insert(user.id, now);
    }

    let prefs = svc::get_prefs(&state.db, user.id).await?.unwrap_or(Value::Null);
    svc::emit_location_updated(&state, &user, &loc, &prefs);
    Ok(ok(json!({ "location": loc, "prefs": prefs })))
}

async fn pause(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let prefs = svc::pause(&state.db, user.id).await?;
    svc::emit_location_removed(&state, user.id, Some("paused"));
    Ok(ok(json!({ "paused": true, "prefs": prefs })))
}

async fn resume(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    body: Option<Json<Value>>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let payload = body.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    let prefs = svc::resume(&state.db, user.id, &payload).await?;
    Ok(ok(json!({ "resumed": true, "prefs": prefs })))
}

async fn stop(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    clear_throttle(user.id);
    let prefs = svc::stop(&state.db, user.id).await?;
    svc::emit_location_removed(&state, user.id, Some("stopped"));
    Ok(ok(json!({ "stopped": true, "prefs": prefs })))
}

async fn visible(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let items = svc::list_visible(&state.db, &user).await?;
    Ok(ok(json!({ "items": items })))
}

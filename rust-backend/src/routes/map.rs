//! Public map endpoints, ported from `src/modules/map/routes.js`.
//!
//! Mounted at `/api/v1/map` by `crate::routes::router`.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Query, State},
    http::header,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde_json::{json, Map, Value};

use crate::{error::ok, services::map as map_service, state::AppState};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/config", get(config))
        .route("/geojson", get(geojson))
        .route("/search", get(search))
        .with_state(state)
}

/// `GET /config` — map defaults, metadata and the public tile configuration.
async fn config(State(state): State<Arc<AppState>>) -> Json<Value> {
    let metadata = map_service::metadata();

    let mut map = Map::new();
    map.insert(
        "center".to_string(),
        metadata.get("center").cloned().unwrap_or(Value::Null),
    );
    map.insert(
        "zoom".to_string(),
        metadata.get("defaultZoom").cloned().unwrap_or(json!(16)),
    );
    map.insert(
        "bounds".to_string(),
        metadata.get("bounds").cloned().unwrap_or(Value::Null),
    );
    map.insert("minZoom".to_string(), json!(13));
    map.insert("maxZoom".to_string(), json!(19));
    map.insert("pitch".to_string(), json!(0));
    map.insert("bearing".to_string(), json!(0));

    ok(json!({
        "map": Value::Object(map),
        "data": metadata,
        "tiles": state.config.tiles.to_public(),
    }))
}

/// `GET /geojson` — the campus document plus metadata, browser-cacheable.
async fn geojson(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    let data = json!({
        "geojson": map_service::geojson(),
        "metadata": map_service::metadata(),
    });
    ([(header::CACHE_CONTROL, "public, max-age=300")], ok(data))
}

/// `GET /search?q=...&limit=...`
async fn search(
    State(_state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let query = params
        .get("q")
        .map(String::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    if query.is_empty() {
        return ok(json!({
            "items": [],
            "query": query,
            "total": 0,
        }));
    }

    let items = map_service::search(&query, params.get("limit").map(String::as_str));
    let total = items.as_array().map_or(0, Vec::len);
    ok(json!({
        "items": items,
        "query": query,
        "total": total,
    }))
}

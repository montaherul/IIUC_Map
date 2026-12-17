//! Notices board endpoint, ported from `src/modules/notices/{routes,service}.js`.
//!
//! Mounted at `/api/v1/notices` by `crate::routes::router`.

use std::sync::Arc;

use axum::{
    extract::State,
    http::Extensions,
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::Row;

use crate::{
    auth::require_auth,
    error::{ok, ApiError, ApiResult},
    state::AppState,
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(list_notices))
        .with_state(state)
}

fn notice_row(r: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": r.try_get::<i64,_>("id").ok(),
        "title": r.try_get::<String,_>("title").ok(),
        "body": r.try_get::<String,_>("body").ok(),
        "is_active": r.try_get::<i64,_>("is_active").unwrap_or(0),
        "created_at": r.try_get::<Option<String>,_>("created_at").ok().flatten(),
        "updated_at": r.try_get::<Option<String>,_>("updated_at").ok().flatten(),
    })
}

async fn list_notices(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let _ = require_auth(&ext)?;
    let rows = sqlx::query(
        "SELECT id, title, body, is_active, created_at, updated_at FROM notices \
         WHERE is_active=1 ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.iter().map(notice_row).collect();
    Ok(ok(json!({"items": items})))
}

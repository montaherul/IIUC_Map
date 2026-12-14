//! Admin audit-log endpoint, ported from the `/admin/audit` route in
//! `src/modules/admin/routes.js`.
//!
//! Mounted at `/api/v1/audit` by `crate::routes::router`.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Query, State},
    http::Extensions,
    routing::get,
    Json, Router,
};
use serde_json::Value;

use crate::{
    auth::require_role,
    error::{ok, ApiResult},
    services::audit,
    state::AppState,
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new().route("/", get(list)).with_state(state)
}

/// `GET /` — admin-only, filtered audit history.
async fn list(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    require_role(&ext, &["admin"])?;
    let items = audit::list(&state.db, &params).await?;
    Ok(ok(items))
}

//! Campus-location REST endpoints, ported from `src/modules/campus/{routes,service}.js`.
//!
//! Mounted at `/api/v1/campus` by `crate::routes::router`.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Path, Query, State},
    http::Extensions,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::{json, Map, Value};
use sqlx::{
    sqlite::{SqliteArguments, SqlitePool},
    Arguments, FromRow,
};

use crate::{
    auth::{now_iso, require_auth, require_role},
    error::{ok, ApiError, ApiResult},
    services::audit,
    state::AppState,
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", patch(update).delete(remove))
        .with_state(state)
}

// --- JavaScript coercion helpers -------------------------------------------

fn db_err(error: sqlx::Error) -> ApiError {
    ApiError::internal(error.to_string())
}

fn audit_err(error: anyhow::Error) -> ApiError {
    ApiError::internal(error.to_string())
}

/// JS truthiness for the scalar JSON values sent by clients.
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number
            .as_f64()
            .is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(_) => true,
    }
}

/// JS `== null` — absent keys and `null`, but not `''`, `0` or `false`.
fn is_nullish(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
}

/// JS `Number(value)` for finite values; `None` stands for `NaN`.
fn number(value: Option<&Value>) -> Option<f64> {
    crate::validation::to_finite_number(value.unwrap_or(&Value::Null), "coordinate")
        .ok()
        .flatten()
}

/// `String(value)` for the scalar JSON kinds used by aliases and text columns.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null | Value::Object(_) | Value::Array(_) => String::new(),
                _ => js_string(item),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `normalizeId(value)` from campus/service.js.
fn normalize_id(value: Option<&Value>) -> Option<i64> {
    if is_nullish(value) || matches!(value, Some(Value::String(text)) if text.is_empty()) {
        return None;
    }
    number(value).map(|number| number as i64)
}

fn valid_coords(lat: Option<f64>, lng: Option<f64>) -> bool {
    matches!(
        (lat, lng),
        (Some(lat), Some(lng))
            if lat >= -90.0 && lat <= 90.0 && lng >= -180.0 && lng <= 180.0
    )
}

/// `String.prototype.slice(0, max)` by UTF-16 code units.
fn truncate_utf16(input: String, max: usize) -> String {
    let mut units = 0usize;
    let mut end = 0usize;
    for (index, ch) in input.char_indices() {
        let width = ch.len_utf16();
        if units + width > max {
            break;
        }
        units += width;
        end = index + ch.len_utf8();
    }
    input[..end].to_string()
}

/// `setAliases()` input normalization: arrays are used verbatim, everything
/// else is stringified and split on commas with each piece trimmed.
fn aliases_from(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().map(js_string).collect(),
        Value::Null => Vec::new(),
        other => js_string(other)
            .split(',')
            .map(str::trim)
            .filter(|alias| !alias.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

fn query_number(value: Option<&String>) -> Option<f64> {
    value
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|number| number.is_finite())
}

// --- Aliases ----------------------------------------------------------------

async fn list_aliases(db: &SqlitePool, entity_id: i64) -> ApiResult<Vec<String>> {
    let aliases = sqlx::query_as::<_, (String,)>(
        "SELECT alias FROM campus_aliases \
         WHERE entity_type = ? AND entity_id = ? AND is_active = 1 ORDER BY alias",
    )
    .bind("campus")
    .bind(entity_id)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    Ok(aliases.into_iter().map(|(alias,)| alias).collect())
}

async fn set_aliases(db: &SqlitePool, entity_id: i64, aliases: &Value) -> ApiResult<()> {
    let mut tx = db.begin().await.map_err(db_err)?;
    sqlx::query("DELETE FROM campus_aliases WHERE entity_type = ? AND entity_id = ?")
        .bind("campus")
        .bind(entity_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

    let now = now_iso();
    for alias in aliases_from(aliases) {
        sqlx::query(
            "INSERT OR IGNORE INTO campus_aliases(entity_type, entity_id, alias, is_active, created_at) \
             VALUES (?, ?, ?, 1, ?)",
        )
        .bind("campus")
        .bind(entity_id)
        .bind(truncate_utf16(alias, 120))
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// --- Rows -------------------------------------------------------------------

const CAMPUS_SELECT: &str =
    "SELECT c.id, c.name, c.description, c.latitude, c.longitude, c.boundary_geojson, \
     c.category_id, c.source, c.verified_at, c.is_verified, c.is_active, c.created_by, \
     c.created_at, c.updated_at, cat.name AS category_name, u.display_name AS created_by_name \
     FROM campus_locations c \
     LEFT JOIN categories cat ON cat.id = c.category_id \
     LEFT JOIN users u ON u.id = c.created_by";

#[derive(FromRow)]
struct CampusRow {
    id: i64,
    name: String,
    description: Option<String>,
    latitude: f64,
    longitude: f64,
    boundary_geojson: Option<String>,
    category_id: Option<i64>,
    source: Option<String>,
    verified_at: Option<String>,
    is_verified: i64,
    is_active: i64,
    created_by: Option<i64>,
    created_at: String,
    updated_at: String,
    category_name: Option<String>,
    created_by_name: Option<String>,
}

fn row_value(row: CampusRow, aliases: Vec<String>) -> Value {
    let mut item = Map::new();
    item.insert("id".to_string(), json!(row.id));
    item.insert("name".to_string(), json!(row.name));
    item.insert("description".to_string(), json!(row.description));
    item.insert("latitude".to_string(), json!(row.latitude));
    item.insert("longitude".to_string(), json!(row.longitude));
    item.insert("boundary_geojson".to_string(), json!(row.boundary_geojson));
    item.insert("category_id".to_string(), json!(row.category_id));
    item.insert("source".to_string(), json!(row.source));
    item.insert("verified_at".to_string(), json!(row.verified_at));
    item.insert("is_verified".to_string(), json!(row.is_verified));
    item.insert("is_active".to_string(), json!(row.is_active));
    item.insert("created_by".to_string(), json!(row.created_by));
    item.insert("created_at".to_string(), json!(row.created_at));
    item.insert("updated_at".to_string(), json!(row.updated_at));
    item.insert("category_name".to_string(), json!(row.category_name));
    item.insert("created_by_name".to_string(), json!(row.created_by_name));
    item.insert("aliases".to_string(), json!(aliases));
    Value::Object(item)
}

async fn get_row(db: &SqlitePool, id: i64) -> ApiResult<Option<CampusRow>> {
    let sql = format!("{CAMPUS_SELECT} WHERE c.id = ?");
    sqlx::query_as::<_, CampusRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(db_err)
}

async fn get_item(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    match get_row(db, id).await? {
        Some(row) => {
            let aliases = list_aliases(db, row.id).await?;
            Ok(Some(row_value(row, aliases)))
        }
        None => Ok(None),
    }
}

// --- Service operations -----------------------------------------------------

async fn list_items(db: &SqlitePool, params: &HashMap<String, String>) -> ApiResult<Vec<Value>> {
    // `if (!includeInactive) where.push('c.is_active = 1')` — with no query
    // parameter this means active-only.
    let include_inactive = params
        .get("includeInactive")
        .is_some_and(|value| !value.is_empty());
    let mut clauses: Vec<&str> = Vec::new();
    let mut args = SqliteArguments::default();

    if !include_inactive {
        clauses.push("c.is_active = 1");
    }
    if let Some(query) = params.get("q").filter(|value| !value.is_empty()) {
        let like = format!("%{query}%");
        clauses.push(
            "(c.name LIKE ? OR c.description LIKE ? OR c.source LIKE ? OR \
             c.id IN (SELECT entity_id FROM campus_aliases WHERE entity_type = ? AND alias LIKE ?))",
        );
        for _ in 0..3 {
            args.add(like.clone())
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
        args.add("campus".to_string())
            .map_err(|error| ApiError::internal(error.to_string()))?;
        args.add(like)
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    if let Some(category) = params.get("categoryId").filter(|value| !value.is_empty()) {
        if let Some(id) = number(Some(&Value::String(category.clone()))) {
            clauses.push("c.category_id = ?");
            args.add(id as i64)
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }
    let verified_only = matches!(
        params.get("verifiedOnly").map(String::as_str),
        Some("1" | "true")
    );
    if verified_only {
        clauses.push("c.is_verified = 1");
    }

    // `Math.min(Number(limit) || 200, 500)` / `Math.max(Number(offset) || 0, 0)`
    let limit = match query_number(params.get("limit")) {
        Some(value) if value != 0.0 => value.min(500.0) as i64,
        _ => 200,
    };
    let offset = query_number(params.get("offset"))
        .map(|value| value.max(0.0) as i64)
        .unwrap_or(0);

    let mut sql = CAMPUS_SELECT.to_string();
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY c.name LIMIT ? OFFSET ?");
    args.add(limit)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    args.add(offset)
        .map_err(|error| ApiError::internal(error.to_string()))?;

    let rows = sqlx::query_as_with::<_, CampusRow, _>(sqlx::AssertSqlSafe(sql.as_str()), args)
        .fetch_all(db)
        .await
        .map_err(db_err)?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let aliases = list_aliases(db, row.id).await?;
        items.push(row_value(row, aliases));
    }
    Ok(items)
}

async fn create_item(db: &SqlitePool, data: &Value, user_id: i64) -> ApiResult<Value> {
    let lat = number(data.get("latitude"));
    let lng = number(data.get("longitude"));
    if !js_truthy(data.get("name")) || !valid_coords(lat, lng) {
        return Err(ApiError::validation("name and valid coordinates required"));
    }

    let optional_text = |key: &str| -> Option<String> {
        data.get(key)
            .filter(|value| js_truthy(Some(value)))
            .map(js_string)
    };

    let name = js_string(data.get("name").unwrap_or(&Value::Null))
        .trim()
        .to_string();
    let now = now_iso();
    let result = sqlx::query(
        "INSERT INTO campus_locations(name, description, latitude, longitude, category_id, source, \
         verified_at, is_verified, is_active, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(name)
    .bind(optional_text("description"))
    .bind(lat)
    .bind(lng)
    .bind(normalize_id(data.get("categoryId")))
    .bind(optional_text("source"))
    .bind(optional_text("verifiedAt"))
    .bind(if js_truthy(data.get("isVerified")) { 1i64 } else { 0 })
    // `data.isActive === false ? 0 : 1` — only literal false deactivates.
    .bind(if matches!(data.get("isActive"), Some(Value::Bool(false))) {
        0i64
    } else {
        1
    })
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(db_err)?;

    let id = result.last_insert_rowid();
    if let Some(aliases) = data
        .get("aliases")
        .filter(|value| js_truthy(Some(value)))
    {
        set_aliases(db, id, aliases).await?;
    }
    get_item(db, id)
        .await?
        .ok_or_else(|| ApiError::internal("failed to re-read campus location"))
}

async fn update_item(db: &SqlitePool, id: i64, data: &Value) -> ApiResult<Option<Value>> {
    let Some(current) = get_row(db, id).await? else {
        return Ok(None);
    };

    let lat = if is_nullish(data.get("latitude")) {
        Some(current.latitude)
    } else {
        number(data.get("latitude"))
    };
    let lng = if is_nullish(data.get("longitude")) {
        Some(current.longitude)
    } else {
        number(data.get("longitude"))
    };
    if !valid_coords(lat, lng) {
        return Err(ApiError::validation("Invalid coordinates"));
    }

    let text_or_current = |key: &str, current: Option<String>| -> Option<String> {
        match data.get(key) {
            Some(value) if !is_nullish(Some(value)) => Some(js_string(value)),
            _ => current,
        }
    };
    let flag_or_current = |key: &str, current: i64| -> i64 {
        match data.get(key) {
            Some(value) if !is_nullish(Some(value)) => {
                if js_truthy(Some(value)) {
                    1
                } else {
                    0
                }
            }
            _ => current,
        }
    };

    let name = match data.get("name") {
        Some(value) if !is_nullish(Some(value)) => js_string(value),
        _ => current.name,
    };
    let category_id = if data.get("categoryId").is_some() {
        normalize_id(data.get("categoryId"))
    } else {
        current.category_id
    };
    let now = now_iso();
    sqlx::query(
        "UPDATE campus_locations SET name=?, description=?, latitude=?, longitude=?, \
         category_id=?, source=?, verified_at=?, is_verified=?, is_active=?, updated_at=? WHERE id=?",
    )
    .bind(name)
    .bind(text_or_current("description", current.description))
    .bind(lat)
    .bind(lng)
    .bind(category_id)
    .bind(text_or_current("source", current.source))
    .bind(text_or_current("verifiedAt", current.verified_at))
    .bind(flag_or_current("isVerified", current.is_verified))
    .bind(flag_or_current("isActive", current.is_active))
    .bind(&now)
    .bind(id)
    .execute(db)
    .await
    .map_err(db_err)?;

    if let Some(aliases) = data.get("aliases") {
        set_aliases(db, id, aliases).await?;
    }
    get_item(db, id).await
}

async fn remove_item(db: &SqlitePool, id: i64) -> ApiResult<bool> {
    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM campus_locations WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?
        .is_some();
    if !exists {
        return Ok(false);
    }

    let now = now_iso();
    let mut tx = db.begin().await.map_err(db_err)?;
    sqlx::query("UPDATE campus_locations SET is_active = 0, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE campus_aliases SET is_active = 0 WHERE entity_type = ? AND entity_id = ?")
        .bind("campus")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(true)
}

// --- Handlers ---------------------------------------------------------------

/// `GET /` — authenticated list with the Node filters and quirks.
async fn list(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    require_auth(&ext)?;
    let items = list_items(&state.db, &params).await?;
    Ok(ok(json!({ "items": items })))
}

/// `POST /` — admin-only create, followed by a `campus.create` audit row.
async fn create(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let item = create_item(&state.db, &body, user.id).await?;
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let name = item.get("name").cloned().unwrap_or(Value::Null);
    audit::write(
        &state.db,
        Some(user.id),
        "campus.create",
        Some("campus_location"),
        Some(&target_id),
        Some(json!({ "name": name })),
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "item": item })))
}

/// `PATCH /:id` — admin-only partial update.
async fn update(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let id = id.parse::<i64>().unwrap_or(-1);
    let Some(item) = update_item(&state.db, id, &body).await? else {
        return Err(ApiError::not_found("Campus location not found"));
    };
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let name = item.get("name").cloned().unwrap_or(Value::Null);
    audit::write(
        &state.db,
        Some(user.id),
        "campus.update",
        Some("campus_location"),
        Some(&target_id),
        Some(json!({ "name": name })),
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "item": item })))
}

/// `DELETE /:id` — admin-only soft delete.
async fn remove(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let id = id.parse::<i64>().unwrap_or(-1);
    if !remove_item(&state.db, id).await? {
        return Err(ApiError::not_found("Campus location not found"));
    }
    let target_id = id.to_string();
    audit::write(
        &state.db,
        Some(user.id),
        "campus.remove",
        Some("campus_location"),
        Some(&target_id),
        None,
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "deleted": true })))
}

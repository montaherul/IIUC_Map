//! Marker REST endpoints, ported from `src/modules/markers/{routes,service}.js`.
//!
//! Mounted at `/api/v1/markers` by `crate::routes::router`.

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
    auth::{now_iso, require_auth, CurrentUser},
    error::{ok, ApiError, ApiResult},
    services::audit,
    state::{AppState, ServerEvent},
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", patch(update).delete(remove))
        .with_state(state)
}

fn db_err(error: sqlx::Error) -> ApiError {
    ApiError::internal(error.to_string())
}

fn audit_err(error: anyhow::Error) -> ApiError {
    ApiError::internal(error.to_string())
}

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

fn is_nullish(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
}

fn number(value: Option<&Value>) -> Option<f64> {
    crate::validation::to_finite_number(value.unwrap_or(&Value::Null), "coordinate")
        .ok()
        .flatten()
}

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

fn valid_coords(lat: Option<f64>, lng: Option<f64>) -> bool {
    matches!(
        (lat, lng),
        (Some(lat), Some(lng))
            if lat >= -90.0 && lat <= 90.0 && lng >= -180.0 && lng <= 180.0
    )
}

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
    .bind("marker")
    .bind(entity_id)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    Ok(aliases.into_iter().map(|(alias,)| alias).collect())
}

async fn set_aliases(db: &SqlitePool, entity_id: i64, aliases: &Value) -> ApiResult<()> {
    let mut tx = db.begin().await.map_err(db_err)?;
    sqlx::query("DELETE FROM campus_aliases WHERE entity_type = ? AND entity_id = ?")
        .bind("marker")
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
        .bind("marker")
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

const MARKER_SELECT: &str =
    "SELECT m.id, m.title, m.description, m.latitude, m.longitude, m.category_id, m.created_by, \
     m.is_active, m.created_at, m.updated_at, cat.name AS category_name, \
     u.display_name AS owner_name FROM markers m \
     LEFT JOIN categories cat ON cat.id = m.category_id \
     JOIN users u ON u.id = m.created_by";

#[derive(FromRow)]
struct MarkerRow {
    id: i64,
    title: String,
    description: Option<String>,
    latitude: f64,
    longitude: f64,
    category_id: Option<i64>,
    created_by: i64,
    is_active: i64,
    created_at: String,
    updated_at: String,
    category_name: Option<String>,
    owner_name: Option<String>,
}

/// `Some(aliases)` adds the `aliases` key; `None` omits it, matching the Node
/// service where only list rows are decorated with aliases.
fn row_value(row: MarkerRow, aliases: Option<Vec<String>>) -> Value {
    let mut item = Map::new();
    item.insert("id".to_string(), json!(row.id));
    item.insert("title".to_string(), json!(row.title));
    item.insert("description".to_string(), json!(row.description));
    item.insert("latitude".to_string(), json!(row.latitude));
    item.insert("longitude".to_string(), json!(row.longitude));
    item.insert("category_id".to_string(), json!(row.category_id));
    item.insert("created_by".to_string(), json!(row.created_by));
    item.insert("is_active".to_string(), json!(row.is_active));
    item.insert("created_at".to_string(), json!(row.created_at));
    item.insert("updated_at".to_string(), json!(row.updated_at));
    item.insert("category_name".to_string(), json!(row.category_name));
    item.insert("owner_name".to_string(), json!(row.owner_name));
    if let Some(aliases) = aliases {
        item.insert("aliases".to_string(), json!(aliases));
    }
    Value::Object(item)
}

async fn get_joined(db: &SqlitePool, id: i64) -> ApiResult<Option<MarkerRow>> {
    let sql = format!("{MARKER_SELECT} WHERE m.id = ?");
    sqlx::query_as::<_, MarkerRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(db_err)
}

/// `getById()` — active markers only, without joined names.
async fn get_active(db: &SqlitePool, id: i64) -> ApiResult<Option<MarkerRow>> {
    let sql = format!(
        "SELECT m.id, m.title, m.description, m.latitude, m.longitude, m.category_id, \
         m.created_by, m.is_active, m.created_at, m.updated_at, \
         NULL AS category_name, NULL AS owner_name \
         FROM markers m WHERE m.id = ? AND m.is_active = 1"
    );
    sqlx::query_as::<_, MarkerRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(db_err)
}

// --- Service operations -----------------------------------------------------

async fn list_items(db: &SqlitePool, params: &HashMap<String, String>) -> ApiResult<Vec<Value>> {
    let mut clauses: Vec<&str> = vec!["m.is_active = 1"];
    let mut args = SqliteArguments::default();

    if let Some(query) = params.get("q").filter(|value| !value.is_empty()) {
        let like = format!("%{query}%");
        clauses.push(
            "(m.title LIKE ? OR m.description LIKE ? OR \
             m.id IN (SELECT entity_id FROM campus_aliases WHERE entity_type = ? AND alias LIKE ?))",
        );
        args.add(like.clone())
            .map_err(|error| ApiError::internal(error.to_string()))?;
        args.add(like.clone())
            .map_err(|error| ApiError::internal(error.to_string()))?;
        args.add("marker".to_string())
            .map_err(|error| ApiError::internal(error.to_string()))?;
        args.add(like)
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    if let Some(category) = params.get("categoryId").filter(|value| !value.is_empty()) {
        if let Some(id) = number(Some(&Value::String(category.clone()))) {
            clauses.push("m.category_id = ?");
            args.add(id as i64)
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }
    if let Some(owner) = params.get("owner").filter(|value| !value.is_empty()) {
        if let Some(id) = number(Some(&Value::String(owner.clone()))) {
            clauses.push("m.created_by = ?");
            args.add(id as i64)
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }

    // `Math.min(Number(limit) || 200, 500)` / `Number(offset) || 0`.
    let limit = match query_number(params.get("limit")) {
        Some(value) if value != 0.0 => value.min(500.0) as i64,
        _ => 200,
    };
    let offset = query_number(params.get("offset")).unwrap_or(0.0) as i64;

    let mut sql = format!(
        "{MARKER_SELECT} WHERE {} ORDER BY m.updated_at DESC LIMIT ? OFFSET ?",
        clauses.join(" AND ")
    );
    args.add(limit)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    args.add(offset)
        .map_err(|error| ApiError::internal(error.to_string()))?;

    let rows = sqlx::query_as_with::<_, MarkerRow, _>(sqlx::AssertSqlSafe(sql.as_str()), args)
        .fetch_all(db)
        .await
        .map_err(db_err)?;

    let include_aliases = params
        .get("includeAliases")
        .map_or(true, |value| !value.is_empty());
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let aliases = if include_aliases {
            Some(list_aliases(db, row.id).await?)
        } else {
            None
        };
        items.push(row_value(row, aliases));
    }
    Ok(items)
}

async fn create_item(db: &SqlitePool, data: &Value, user_id: i64) -> ApiResult<Value> {
    let lat = number(data.get("latitude"));
    let lng = number(data.get("longitude"));
    if !js_truthy(data.get("title")) || !valid_coords(lat, lng) {
        return Err(ApiError::validation("title and valid coordinates required"));
    }

    let description = data
        .get("description")
        .filter(|value| js_truthy(Some(value)))
        .map(js_string);
    let category_id = data
        .get("categoryId")
        .filter(|value| js_truthy(Some(value)))
        .map(js_string);
    let now = now_iso();
    let result = sqlx::query(
        "INSERT INTO markers(title, description, latitude, longitude, category_id, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(js_string(data.get("title").unwrap_or(&Value::Null)).trim().to_string())
    .bind(description)
    .bind(lat)
    .bind(lng)
    .bind(category_id)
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
    get_joined(db, id)
        .await?
        .ok_or_else(|| ApiError::internal("failed to re-read marker"))
        .map(|row| row_value(row, None))
}

enum UpdateResult {
    NotFound,
    Forbidden,
    Item(Value),
}

async fn update_item(db: &SqlitePool, id: i64, data: &Value, user: &CurrentUser) -> ApiResult<UpdateResult> {
    let Some(current) = get_active(db, id).await? else {
        return Ok(UpdateResult::NotFound);
    };
    if user.role != "admin" && current.created_by != user.id {
        return Ok(UpdateResult::Forbidden);
    }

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
    let title = match data.get("title") {
        Some(value) if !is_nullish(Some(value)) => js_string(value),
        _ => current.title,
    };
    let now = now_iso();
    sqlx::query(
        "UPDATE markers SET title=?, description=?, latitude=?, longitude=?, category_id=?, updated_at=? WHERE id=?",
    )
    .bind(title)
    .bind(text_or_current("description", current.description))
    .bind(lat)
    .bind(lng)
    .bind(text_or_current("categoryId", current.category_id.map(|id| id.to_string())))
    .bind(&now)
    .bind(id)
    .execute(db)
    .await
    .map_err(db_err)?;

    if let Some(aliases) = data.get("aliases") {
        set_aliases(db, id, aliases).await?;
    }
    let item = get_joined(db, id)
        .await?
        .ok_or_else(|| ApiError::internal("failed to re-read marker"))
        .map(|row| row_value(row, None))?;
    Ok(UpdateResult::Item(item))
}

enum RemoveResult {
    NotFound,
    Forbidden,
    Deleted,
}

async fn remove_item(db: &SqlitePool, id: i64, user: &CurrentUser) -> ApiResult<RemoveResult> {
    let Some(current) = get_active(db, id).await? else {
        return Ok(RemoveResult::NotFound);
    };
    if user.role != "admin" && current.created_by != user.id {
        return Ok(RemoveResult::Forbidden);
    }

    let now = now_iso();
    let mut tx = db.begin().await.map_err(db_err)?;
    sqlx::query("UPDATE markers SET is_active = 0, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE campus_aliases SET is_active = 0 WHERE entity_type = ? AND entity_id = ?")
        .bind("marker")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(RemoveResult::Deleted)
}

// --- Handlers ---------------------------------------------------------------

/// `GET /` — authenticated marker list.
async fn list(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    require_auth(&ext)?;
    let items = list_items(&state.db, &params).await?;
    Ok(ok(json!({ "items": items })))
}

/// `POST /` — any authenticated user; emits `marker:created`.
async fn create(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let item = create_item(&state.db, &body, user.id).await?;
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let title = item.get("title").cloned().unwrap_or(Value::Null);
    audit::write(
        &state.db,
        Some(user.id),
        "marker.create",
        Some("marker"),
        Some(&target_id),
        Some(json!({ "title": title })),
    )
    .await
    .map_err(audit_err)?;
    state.emit(ServerEvent::MarkerCreated(item.clone()));
    Ok(ok(json!({ "item": item })))
}

/// `PATCH /:id` — owner or admin; emits `marker:updated`.
async fn update(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let id = id.parse::<i64>().unwrap_or(-1);
    let item = match update_item(&state.db, id, &body, &user).await? {
        UpdateResult::NotFound => return Err(ApiError::not_found("Marker not found")),
        UpdateResult::Forbidden => return Err(ApiError::forbidden_message("Not marker owner")),
        UpdateResult::Item(item) => item,
    };
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let title = item.get("title").cloned().unwrap_or(Value::Null);
    audit::write(
        &state.db,
        Some(user.id),
        "marker.update",
        Some("marker"),
        Some(&target_id),
        Some(json!({ "title": title })),
    )
    .await
    .map_err(audit_err)?;
    state.emit(ServerEvent::MarkerUpdated(item.clone()));
    Ok(ok(json!({ "item": item })))
}

/// `DELETE /:id` — owner or admin; emits `marker:deleted`.
async fn remove(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let user = require_auth(&ext)?;
    let id = id.parse::<i64>().unwrap_or(-1);
    match remove_item(&state.db, id, &user).await? {
        RemoveResult::NotFound => return Err(ApiError::not_found("Marker not found")),
        RemoveResult::Forbidden => return Err(ApiError::forbidden_message("Not marker owner")),
        RemoveResult::Deleted => {}
    }
    let target_id = id.to_string();
    audit::write(
        &state.db,
        Some(user.id),
        "marker.delete",
        Some("marker"),
        Some(&target_id),
        None,
    )
    .await
    .map_err(audit_err)?;
    state.emit(ServerEvent::MarkerDeleted(id));
    Ok(ok(json!({ "deleted": true })))
}

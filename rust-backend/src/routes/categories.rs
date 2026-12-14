//! Category REST endpoints, ported from `src/modules/categories/{routes,service}.js`.
//!
//! Mounted at `/api/v1/categories` by `crate::routes::router`.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Path, Query, State},
    http::Extensions,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde_json::{json, Map, Value};
use sqlx::{
    error::DatabaseError,
    sqlite::{SqliteArguments, SqlitePool},
    Arguments, FromRow,
};

use crate::{
    auth::{require_auth, require_role},
    error::{ok, ApiError, ApiResult},
    services::audit,
    state::AppState,
    validation::{as_string, validate_id, LIMITS},
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", patch(update).delete(remove))
        .with_state(state)
}

const KINDS: [&str; 2] = ["campus", "marker"];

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

/// JS `String(value)` for the kinds accepted as `kind` by the Node service.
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

/// `String(kind || '').trim()` — falsy inputs become an empty (invalid) kind.
fn kind_or_empty(value: Option<&Value>) -> String {
    match value {
        Some(value) if js_truthy(Some(value)) => js_string(value),
        _ => String::new(),
    }
}

fn is_conflict(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db_error) if db_error.is_unique_violation())
}

#[derive(FromRow)]
struct CategoryRow {
    id: i64,
    name: String,
    kind: String,
    is_active: i64,
    icon: Option<String>,
    colour: Option<String>,
    sort_order: i64,
}

fn row_value(row: CategoryRow) -> Value {
    let mut item = Map::new();
    item.insert("id".to_string(), json!(row.id));
    item.insert("name".to_string(), json!(row.name));
    item.insert("kind".to_string(), json!(row.kind));
    item.insert("is_active".to_string(), json!(row.is_active));
    item.insert("icon".to_string(), json!(row.icon));
    item.insert("colour".to_string(), json!(row.colour));
    item.insert("sort_order".to_string(), json!(row.sort_order));
    Value::Object(item)
}

// --- Service operations -----------------------------------------------------

async fn get_by_id(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    let row = sqlx::query_as::<_, CategoryRow>(
        "SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_err)?;
    Ok(row.map(row_value))
}

async fn list_items(db: &SqlitePool, params: &HashMap<String, String>) -> ApiResult<Vec<Value>> {
    let mut clauses: Vec<&str> = Vec::new();
    let mut args = SqliteArguments::default();

    let include_inactive = params
        .get("includeInactive")
        .is_some_and(|value| !value.is_empty());
    if !include_inactive {
        clauses.push("is_active = 1");
    }

    if let Some(kind) = params.get("kind").filter(|value| !value.is_empty()) {
        let kind = kind.trim();
        if !KINDS.contains(&kind) {
            return Err(ApiError::validation("kind is invalid"));
        }
        clauses.push("kind = ?");
        args.add(kind.to_string())
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }

    if let Some(query) = params.get("q").filter(|value| !value.is_empty()) {
        if let Some(query) = as_string(
            &Value::String(query.clone()),
            "q",
            false,
            Some(200),
        )? {
            clauses.push("name LIKE ?");
            args.add(format!("%{query}%"))
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }

    let mut sql = String::from(
        "SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories",
    );
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY kind, name");

    let rows = sqlx::query_as_with::<_, CategoryRow, _>(sqlx::AssertSqlSafe(sql.as_str()), args)
        .fetch_all(db)
        .await
        .map_err(db_err)?;
    Ok(rows.into_iter().map(row_value).collect())
}

async fn create_item(db: &SqlitePool, data: &Value) -> ApiResult<Value> {
    let name = as_string(
        data.get("name").unwrap_or(&Value::Null),
        "name",
        true,
        Some(LIMITS.categoryName),
    )?
    .unwrap_or_default();
    let kind = kind_or_empty(data.get("kind"));
    if !KINDS.contains(&kind.trim()) {
        return Err(ApiError::validation("kind must be campus or marker"));
    }

    let id = match sqlx::query("INSERT INTO categories(name, kind, is_active) VALUES (?, ?, 1)")
        .bind(name)
        .bind(kind.trim())
        .execute(db)
        .await
    {
        Ok(result) => result.last_insert_rowid(),
        Err(error) if is_conflict(&error) => {
            return Err(ApiError::conflict("Category already exists for that kind"))
        }
        Err(error) => return Err(db_err(error)),
    };
    get_by_id(db, id)
        .await?
        .ok_or_else(|| ApiError::internal("failed to re-read category"))
}

async fn update_item(db: &SqlitePool, id: i64, data: &Value) -> ApiResult<Option<Value>> {
    let Some(current) = get_by_id(db, id).await? else {
        return Ok(None);
    };

    let name = match data.get("name") {
        Some(value) if !is_nullish(Some(value)) => as_string(
            value,
            "name",
            true,
            Some(LIMITS.categoryName),
        )?
        .unwrap_or_default(),
        _ => current
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    };
    let kind = match data.get("kind") {
        Some(value) if !is_nullish(Some(value)) => js_string(value),
        _ => current
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    };
    if !KINDS.contains(&kind.trim()) {
        return Err(ApiError::validation("kind must be campus or marker"));
    }
    let active = match data.get("isActive") {
        Some(value) if !is_nullish(Some(value)) => {
            if js_truthy(Some(value)) {
                1i64
            } else {
                0
            }
        }
        _ => current
            .get("is_active")
            .and_then(Value::as_i64)
            .unwrap_or(0),
    };

    let result = sqlx::query("UPDATE categories SET name=?, kind=?, is_active=? WHERE id=?")
        .bind(name)
        .bind(kind.trim())
        .bind(active)
        .bind(id)
        .execute(db)
        .await;
    match result {
        Ok(_) => {}
        Err(error) if is_conflict(&error) => {
            return Err(ApiError::conflict("Category already exists for that kind"))
        }
        Err(error) => return Err(db_err(error)),
    }
    get_by_id(db, id).await
}

async fn remove_item(db: &SqlitePool, id: i64) -> ApiResult<()> {
    let campus_ref = sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM campus_locations WHERE category_id = ? AND is_active = 1 LIMIT 1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_err)?;
    let marker_ref = sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM markers WHERE category_id = ? AND is_active = 1 LIMIT 1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_err)?;
    if campus_ref.is_some() || marker_ref.is_some() {
        return Err(ApiError::conflict(
            "Category is referenced and cannot be deleted; reassign or deactivate references",
        ));
    }
    sqlx::query("UPDATE categories SET is_active = 0 WHERE id = ?")
        .bind(id)
        .execute(db)
        .await
        .map_err(db_err)?;
    Ok(())
}

// --- Handlers ---------------------------------------------------------------

/// `GET /` — authenticated list; `kind` may only be `campus` or `marker`.
async fn list(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    require_auth(&ext)?;
    let items = list_items(&state.db, &params).await?;
    Ok(ok(json!({ "items": items })))
}

/// `POST /` — admin-only create. `icon`, `colour` and `sortOrder` are ignored.
async fn create(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let item = create_item(&state.db, &body).await?;
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let details = json!({
        "name": item.get("name").cloned().unwrap_or(Value::Null),
        "kind": item.get("kind").cloned().unwrap_or(Value::Null),
    });
    audit::write(
        &state.db,
        Some(user.id),
        "category.create",
        Some("category"),
        Some(&target_id),
        Some(details),
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "item": item })))
}

/// `PATCH /:id` — admin-only partial update of name/kind/isActive.
async fn update(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let id = validate_id(&Value::String(id), "id")?;
    let Some(item) = update_item(&state.db, id, &body).await? else {
        return Err(ApiError::not_found("Category not found"));
    };
    let target_id = item.get("id").map(|id| id.to_string()).unwrap_or_default();
    let details = json!({
        "name": item.get("name").cloned().unwrap_or(Value::Null),
        "kind": item.get("kind").cloned().unwrap_or(Value::Null),
    });
    audit::write(
        &state.db,
        Some(user.id),
        "category.update",
        Some("category"),
        Some(&target_id),
        Some(details),
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "item": item })))
}

/// `DELETE /:id` — soft-deactivate unless active rows still reference it.
async fn remove(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let user = require_role(&ext, &["admin"])?;
    let id = validate_id(&Value::String(id), "id")?;
    let Some(current) = get_by_id(&state.db, id).await? else {
        return Err(ApiError::not_found("Category not found"));
    };
    remove_item(&state.db, id).await?;
    let target_id = id.to_string();
    let details = json!({
        "name": current.get("name").cloned().unwrap_or(Value::Null),
        "kind": current.get("kind").cloned().unwrap_or(Value::Null),
    });
    audit::write(
        &state.db,
        Some(user.id),
        "category.remove",
        Some("category"),
        Some(&target_id),
        Some(details),
    )
    .await
    .map_err(audit_err)?;
    Ok(ok(json!({ "deleted": true })))
}

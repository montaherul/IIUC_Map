//! Admin REST endpoints, ported from `src/modules/admin/{routes,service}.js`.
//!
//! Mounted at `/api/v1/admin` by `crate::routes::router`.

use std::{collections::HashMap, fs, sync::Arc};

use axum::{
    extract::{Path, Query, State},
    http::Extensions,
    routing::{get, patch, post},
    Json, Router,
};
use base64::Engine;
use rand::{rngs::OsRng, TryRngCore};
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};

use crate::{
    auth::{now_iso, require_role},
    error::{ok, ApiError, ApiResult},
    services::audit,
    state::AppState,
    validation::{self, LIMITS},
};

const STALE_AFTER_MS: i64 = 60_000;

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/stats", get(stats))
        .route("/users", get(list_users).post(create_user))
        .route(
            "/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        .route("/users/{id}/approve", post(approve_user))
        .route("/users/{id}/reject", post(reject_user))
        .route("/users/{id}/password-reset", post(reset_user_password))
        .route("/campus", get(list_campus).post(create_campus))
        .route("/campus/{id}", patch(update_campus).delete(delete_campus))
        .route("/markers", get(list_markers))
        .route(
            "/markers/{id}",
            get(get_marker).patch(update_marker).delete(delete_marker),
        )
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            patch(update_category).delete(delete_category),
        )
        .route("/audit", get(list_audit))
        .route("/locations", get(location_aggregate))
        .route("/locations/{user_id}", get(location_lookup))
        .route("/settings", get(list_settings))
        .route("/settings/{key}", get(get_setting).put(put_setting))
        .route("/system-health", get(system_health))
        .route("/notices", get(list_notices).post(create_notice))
        .route("/notices/{id}", patch(update_notice).delete(delete_notice))
        .with_state(state)
}

fn db_err(e: sqlx::Error) -> ApiError {
    ApiError::internal(e.to_string())
}
fn audit_err(e: anyhow::Error) -> ApiError {
    ApiError::internal(e.to_string())
}
fn admin(ext: &Extensions) -> ApiResult<crate::auth::CurrentUser> {
    require_role(ext, &["admin"])
}
fn q(params: &HashMap<String, String>, key: &str) -> Option<String> {
    params.get(key).cloned().filter(|s| !s.is_empty())
}
fn q_i64(params: &HashMap<String, String>, key: &str) -> Option<i64> {
    q(params, key).and_then(|v| v.trim().parse::<i64>().ok())
}
fn parse_id(value: &str, field: &str) -> ApiResult<i64> {
    let n = value
        .trim()
        .parse::<i64>()
        .map_err(|_| ApiError::validation(format!("{field} is invalid")))?;
    if n <= 0 {
        return Err(ApiError::validation(format!("{field} is invalid")));
    }
    Ok(n)
}
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn iso_from_ms(ms: i64) -> String {
    let datetime = time::OffsetDateTime::UNIX_EPOCH + time::Duration::milliseconds(ms);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second(),
        datetime.millisecond(),
    )
}
fn cutoff_iso() -> String {
    iso_from_ms(now_ms() - STALE_AFTER_MS)
}
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}
fn as_trimmed_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => {
            let t = s.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        }
        Some(Value::Null) | None => None,
        Some(other) => {
            let t = js_string(other).trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        }
    }
}
fn user_value(row: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": row.try_get::<i64, _>("id").ok(),
        "email": row.try_get::<String, _>("email").ok(),
        "display_name": row.try_get::<String, _>("display_name").ok(),
        "is_active": row.try_get::<i64, _>("is_active").unwrap_or(0) != 0,
        "approval_status": row.try_get::<Option<String>, _>("approval_status").ok().flatten().unwrap_or_else(|| "approved".to_string()),
        "approved_at": row.try_get::<Option<String>, _>("approved_at").ok().flatten(),
        "approved_by": row.try_get::<Option<i64>, _>("approved_by").ok().flatten(),
        "rejection_reason": row.try_get::<Option<String>, _>("rejection_reason").ok().flatten(),
        "created_at": row.try_get::<Option<String>, _>("created_at").ok().flatten(),
        "updated_at": row.try_get::<Option<String>, _>("updated_at").ok().flatten(),
        "role": row.try_get::<String, _>("role").ok(),
    })
}

async fn get_user_row(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    let row = sqlx::query(
        "SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status, u.approved_at, u.approved_by, u.rejection_reason, u.created_at, u.updated_at, r.name AS role \
         FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_err)?;
    Ok(row.map(|r| user_value(&r)))
}

async fn active_admin_count(db: &SqlitePool, exclude_user_id: Option<i64>) -> ApiResult<i64> {
    let n = if let Some(id) = exclude_user_id {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id WHERE r.name='admin' AND u.is_active=1 AND u.id <> ?")
            .bind(id).fetch_one(db).await.map_err(db_err)?
    } else {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id WHERE r.name='admin' AND u.is_active=1")
            .fetch_one(db).await.map_err(db_err)?
    };
    Ok(n)
}

async fn assert_not_last_admin(db: &SqlitePool, target_user_id: i64, action: &str) -> ApiResult<()> {
    let row = sqlx::query("SELECT u.id, u.is_active, r.name AS role FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?")
        .bind(target_user_id).fetch_optional(db).await.map_err(db_err)?;
    let Some(row) = row else { return Ok(()); };
    let role: String = row.try_get("role").unwrap_or_default();
    let is_active = row.try_get::<i64, _>("is_active").unwrap_or(0) != 0;
    if role == "admin" && is_active && active_admin_count(db, Some(target_user_id)).await? < 1 {
        return Err(ApiError::forbidden_message(format!(
            "Cannot {action} the last active admin"
        )));
    }
    Ok(())
}

async fn disable_user_side_effects(db: &SqlitePool, user_id: i64, now: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM live_locations WHERE user_id=?")
        .bind(user_id)
        .execute(db)
        .await
        .map_err(db_err)?;
    sqlx::query("UPDATE sharing_preferences SET is_sharing=0, audience='none', expires_at=NULL, updated_at=? WHERE user_id=?")
        .bind(now)
        .bind(user_id)
        .execute(db)
        .await
        .map_err(db_err)?;
    Ok(())
}

fn validate_role(role: &str) -> ApiResult<String> {
    let r = role.trim().to_lowercase();
    if !["admin", "teacher", "student"].contains(&r.as_str()) {
        return Err(ApiError::validation("Role must be admin, teacher or student"));
    }
    Ok(r)
}

// --- Dashboard ---
async fn stats(State(state): State<Arc<AppState>>, ext: Extensions) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let now = now_iso();
    let cutoff = cutoff_iso();
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM users")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let active_users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM users WHERE is_active=1")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let pending_users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM users WHERE approval_status='pending'")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let campus: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM campus_locations WHERE is_active=1")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let markers: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM markers WHERE is_active=1")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let live: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM live_locations WHERE recorded_at > ? AND (expires_at IS NULL OR expires_at > ?)")
        .bind(&cutoff).bind(&now).fetch_one(&state.db).await.map_err(db_err)?;
    let sharing: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM sharing_preferences WHERE is_sharing=1")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let audit_count: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM audit_logs")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let categories: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM categories WHERE is_active=1")
        .fetch_one(&state.db)
        .await
        .map_err(db_err)?;
    let by_role_rows = sqlx::query("SELECT r.name AS role, COUNT(u.id) AS count FROM roles r LEFT JOIN users u ON u.role_id=r.id GROUP BY r.id, r.name ORDER BY r.name")
        .fetch_all(&state.db).await.map_err(db_err)?;
    let by_role: Vec<Value> = by_role_rows
        .into_iter()
        .map(|r| {
            json!({
                "role": r.try_get::<String,_>("role").ok(),
                "count": r.try_get::<i64,_>("count").unwrap_or(0)
            })
        })
        .collect();
    let socket_clients = state
        .io
        .get()
        .map(|io| io.sockets().len() as i64)
        .unwrap_or(0);
    Ok(ok(json!({"stats": {
        "users": users,
        "activeUsers": active_users,
        "pendingUsers": pending_users,
        "campusLocations": campus,
        "markers": markers,
        "liveSharing": live,
        "sharingEnabled": sharing,
        "auditLogs": audit_count,
        "categories": categories,
        "usersByRole": by_role,
        "socketClients": socket_clients,
        "generatedAt": now
    }})))
}

// --- Users ---
async fn list_users(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if let Some(qs) = q(&params, "q") {
        clauses.push("(u.email LIKE ? OR u.display_name LIKE ?)".to_string());
        let like = format!("%{}%", qs);
        binds.push(Value::String(like.clone()));
        binds.push(Value::String(like));
    }
    if let Some(role) = q(&params, "role") {
        clauses.push("r.name = ?".to_string());
        binds.push(Value::String(role));
    }
    match q(&params, "active").as_deref() {
        Some("0") | Some("false") => clauses.push("u.is_active = 0".to_string()),
        Some("1") | Some("true") => clauses.push("u.is_active = 1".to_string()),
        _ => {}
    }
    if let Some(status) = q(&params, "status") {
        clauses.push("u.approval_status = ?".to_string());
        binds.push(Value::String(status));
    }
    let limit = q_i64(&params, "limit").unwrap_or(200).clamp(1, 500);
    let offset = q_i64(&params, "offset").unwrap_or(0).max(0);
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let count_sql = format!("SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id {where_sql}");
    let mut count_q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql.as_str()));
    for b in &binds {
        count_q = bind_value_scalar_i64(count_q, b);
    }
    let total = count_q.fetch_one(&state.db).await.map_err(db_err)?;

    let list_sql = format!(
        "SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status, u.approved_at, u.approved_by, u.rejection_reason, u.created_at, u.updated_at, r.name AS role \
         FROM users u JOIN roles r ON r.id=u.role_id {where_sql} ORDER BY u.created_at DESC LIMIT ? OFFSET ?"
    );
    let mut list_q = sqlx::query(sqlx::AssertSqlSafe(list_sql.as_str()));
    for b in &binds {
        list_q = bind_value_query(list_q, b);
    }
    list_q = list_q.bind(limit).bind(offset);
    let rows = list_q.fetch_all(&state.db).await.map_err(db_err)?;
    let items: Vec<Value> = rows.iter().map(user_value).collect();
    Ok(ok(json!({"items": items, "total": total, "limit": limit, "offset": offset})))
}

fn bind_value_query<'q>(
    q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    v: &'q Value,
) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    match v {
        Value::String(s) => q.bind(s.as_str()),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                q.bind(i)
            } else if let Some(f) = n.as_f64() {
                q.bind(f)
            } else {
                q.bind(n.to_string())
            }
        }
        Value::Bool(b) => q.bind(if *b { 1i64 } else { 0i64 }),
        _ => q.bind(v.to_string()),
    }
}
fn bind_value_scalar_i64<'q>(
    q: sqlx::query::QueryScalar<'q, sqlx::Sqlite, i64, sqlx::sqlite::SqliteArguments>,
    v: &'q Value,
) -> sqlx::query::QueryScalar<'q, sqlx::Sqlite, i64, sqlx::sqlite::SqliteArguments> {
    match v {
        Value::String(s) => q.bind(s.as_str()),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                q.bind(i)
            } else if let Some(f) = n.as_f64() {
                q.bind(f)
            } else {
                q.bind(n.to_string())
            }
        }
        Value::Bool(b) => q.bind(if *b { 1i64 } else { 0i64 }),
        _ => q.bind(v.to_string()),
    }
}

async fn get_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    let item = get_user_row(&state.db, uid).await?;
    let Some(item) = item else { return Err(ApiError::not_found("User not found")); };
    Ok(ok(json!({"item": item})))
}

async fn create_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let email = validation::normalize_email(body.get("email").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("email is required"))?;
    let display_name = validation::as_string(body.get("displayName").or(body.get("display_name")).unwrap_or(&Value::Null), "displayName", true, Some(LIMITS.displayName))?
        .ok_or_else(|| ApiError::validation("displayName is required"))?;
    let role_name = validate_role(body.get("role").and_then(|v| v.as_str()).unwrap_or("student"))?;
    let password = validation::validate_password(body.get("password").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("password is required"))?;

    let existing = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE lower(email)=?")
        .bind(&email).fetch_optional(&state.db).await.map_err(db_err)?;
    if existing.is_some() {
        return Err(ApiError::conflict("A user with that email already exists"));
    }
    let role_row = sqlx::query_scalar::<_, i64>("SELECT id FROM roles WHERE name=?")
        .bind(&role_name).fetch_optional(&state.db).await.map_err(db_err)?;
    let Some(role_id) = role_row else {
        return Err(ApiError::validation("Role unavailable"));
    };
    let now = now_iso();
    let hash = crate::auth::hash_password(&password).await?;
    let user_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO users(email, password_hash, display_name, role_id, is_active, approval_status, approved_at, approved_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 1, 'approved', ?, ?, ?, ?) RETURNING id",
    )
    .bind(&email).bind(&hash).bind(&display_name).bind(role_id)
    .bind(&now).bind(actor.id).bind(&now).bind(&now)
    .fetch_one(&state.db).await.map_err(db_err)?;

    sqlx::query("INSERT OR IGNORE INTO sharing_preferences(user_id, is_sharing, audience, updated_at) VALUES (?, 0, 'none', ?)")
        .bind(user_id).bind(&now).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "user.create", Some("user"), Some(&user_id.to_string()), Some(json!({"role": role_name}))).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, user_id).await?.ok_or_else(|| ApiError::internal("User not found after create"))?;
    Ok(ok(json!({"item": item})))
}

async fn update_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    if body.get("role").is_some() && !body.get("role").unwrap().is_null() {
        return set_user_role_inner(&state, uid, body.get("role").and_then(|v| v.as_str()).unwrap_or(""), actor.id).await;
    }
    if let Some(v) = body.get("isActive") {
        if !v.is_null() {
            let active = validation::validate_bool(v, "isActive", Some(false))?.unwrap_or(false);
            return set_user_active_inner(&state, uid, active, actor.id).await;
        }
    }
    if body.get("displayName").is_some() || body.get("display_name").is_some() || body.get("email").is_some() {
        return update_user_details_inner(&state, uid, &body, actor.id).await;
    }
    Err(ApiError::validation("Provide role, isActive, displayName or email"))
}

async fn set_user_role_inner(state: &Arc<AppState>, uid: i64, role_name: &str, actor_id: i64) -> ApiResult<Json<Value>> {
    let target = get_user_row(&state.db, uid).await?;
    let Some(target) = target else { return Err(ApiError::not_found("User not found")); };
    let role_name = validate_role(role_name)?;
    let role_id = sqlx::query_scalar::<_, i64>("SELECT id FROM roles WHERE name=?")
        .bind(&role_name).fetch_optional(&state.db).await.map_err(db_err)?;
    let Some(role_id) = role_id else { return Err(ApiError::validation("Unknown role")); };
    let target_role = target.get("role").and_then(|v| v.as_str()).unwrap_or("");
    if target_role == "admin" && role_name != "admin" {
        if uid == actor_id { return Err(ApiError::forbidden_message("Cannot demote own admin account")); }
        assert_not_last_admin(&state.db, uid, "demote").await?;
    }
    sqlx::query("UPDATE users SET role_id=?, updated_at=? WHERE id=?")
        .bind(role_id).bind(now_iso()).bind(uid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor_id), "user.role_change", Some("user"), Some(&uid.to_string()), Some(json!({"from": target_role, "to": role_name}))).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn set_user_active_inner(state: &Arc<AppState>, uid: i64, active: bool, actor_id: i64) -> ApiResult<Json<Value>> {
    let row = sqlx::query("SELECT u.id, u.is_active, u.approval_status, r.name AS role FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?")
        .bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    let Some(row) = row else { return Err(ApiError::not_found("User not found")); };
    let prev_active = row.try_get::<i64,_>("is_active").unwrap_or(0) != 0;
    let role: String = row.try_get("role").unwrap_or_default();
    if !active {
        if uid == actor_id { return Err(ApiError::forbidden_message("Cannot disable own account")); }
        if role == "admin" && prev_active && active_admin_count(&state.db, Some(uid)).await? < 1 {
            return Err(ApiError::forbidden_message("Cannot deactivate the last active admin"));
        }
    }
    let now = now_iso();
    if active {
        sqlx::query("UPDATE users SET is_active=1, approval_status='approved', approved_at=COALESCE(approved_at, ?), approved_by=COALESCE(approved_by, ?), rejection_reason=NULL, updated_at=? WHERE id=?")
            .bind(&now).bind(actor_id).bind(&now).bind(uid).execute(&state.db).await.map_err(db_err)?;
    } else {
        sqlx::query("UPDATE users SET is_active=0, updated_at=? WHERE id=?")
            .bind(&now).bind(uid).execute(&state.db).await.map_err(db_err)?;
    }
    if !active {
        disable_user_side_effects(&state.db, uid, &now).await?;
    }
    audit::write(&state.db, Some(actor_id), if active {"user.enable"} else {"user.disable"}, Some("user"), Some(&uid.to_string()), Some(json!({"previousActive": prev_active}))).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn update_user_details_inner(state: &Arc<AppState>, uid: i64, body: &Value, actor_id: i64) -> ApiResult<Json<Value>> {
    let current = get_user_row(&state.db, uid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("User not found")); };
    let name = if body.get("displayName").is_some() || body.get("display_name").is_some() {
        validation::as_string(body.get("displayName").or(body.get("display_name")).unwrap_or(&Value::Null), "displayName", true, Some(LIMITS.displayName))?
            .ok_or_else(|| ApiError::validation("displayName is required"))?
    } else {
        current.get("display_name").and_then(|v| v.as_str()).unwrap_or("").to_string()
    };
    let email = if let Some(e) = body.get("email") {
        validation::normalize_email(e, true)?.ok_or_else(|| ApiError::validation("email is required"))?
    } else {
        current.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string()
    };
    let dup = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE lower(email)=? AND id<>?")
        .bind(&email).bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    if dup.is_some() {
        return Err(ApiError::conflict("A user with that email already exists"));
    }
    sqlx::query("UPDATE users SET email=?, display_name=?, updated_at=? WHERE id=?")
        .bind(&email).bind(&name).bind(now_iso()).bind(uid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor_id), "user.update", Some("user"), Some(&uid.to_string()), Some(json!({"fields":["email","display_name"]}))).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn approve_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE id=?").bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    if exists.is_none() { return Err(ApiError::not_found("User not found")); }
    let now = now_iso();
    sqlx::query("UPDATE users SET is_active=1, approval_status='approved', approved_at=?, approved_by=?, rejection_reason=NULL, updated_at=? WHERE id=?")
        .bind(&now).bind(actor.id).bind(&now).bind(uid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "user.approve", Some("user"), Some(&uid.to_string()), None).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn reject_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    let row = sqlx::query("SELECT id, is_active, approval_status FROM users WHERE id=?").bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    if row.is_none() { return Err(ApiError::not_found("User not found")); }
    if uid == actor.id { return Err(ApiError::forbidden_message("Cannot reject own account")); }
    assert_not_last_admin(&state.db, uid, "reject").await?;
    let reason = body.get("reason").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let reason = match reason {
        Some(r) => {
            let v = Value::String(r);
            Some(validation::as_string(&v, "reason", true, Some(LIMITS.reason))?.ok_or_else(|| ApiError::validation("reason is required"))?)
        }
        None => None,
    };
    let now = now_iso();
    sqlx::query("UPDATE users SET is_active=0, approval_status='rejected', rejection_reason=?, updated_at=? WHERE id=?")
        .bind(&reason).bind(&now).bind(uid).execute(&state.db).await.map_err(db_err)?;
    disable_user_side_effects(&state.db, uid, &now).await?;
    audit::write(&state.db, Some(actor.id), "user.reject", Some("user"), Some(&uid.to_string()), Some(json!({"reason": reason}))).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn delete_user(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    if uid == actor.id {
        return Err(ApiError::forbidden_message("Cannot delete own account"));
    }
    assert_not_last_admin(&state.db, uid, "delete").await?;
    if get_user_row(&state.db, uid).await?.is_none() {
        return Err(ApiError::not_found("User not found"));
    }
    // Hard delete with cleanup (markers.created_by is NOT NULL -> remove the
    // user's markers; campus/audit references are nulled; sharing/audience
    // rows go explicitly; sessions live in the separate session DB).
    sqlx::query("DELETE FROM markers WHERE created_by=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("UPDATE campus_locations SET created_by=NULL WHERE created_by=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("UPDATE audit_logs SET actor_user_id=NULL WHERE actor_user_id=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("UPDATE users SET approved_by=NULL WHERE approved_by=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    // verified_by/updated_by only exist in DBs where the plan2 migrations
    // ran; best-effort so deletion still works where they are absent.
    let _ = sqlx::query("UPDATE campus_locations SET verified_by=NULL, updated_by=NULL WHERE verified_by=? OR updated_by=?")
        .bind(uid).bind(uid).execute(&state.db).await;
    let _ = sqlx::query("UPDATE categories SET updated_by=NULL WHERE updated_by=?")
        .bind(uid).execute(&state.db).await;
    sqlx::query("DELETE FROM location_audience_members WHERE user_id=? OR viewer_id=?")
        .bind(uid).bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("DELETE FROM live_locations WHERE user_id=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("DELETE FROM sharing_preferences WHERE user_id=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    sqlx::query("DELETE FROM users WHERE id=?")
        .bind(uid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "user.delete", Some("user"), Some(&uid.to_string()), Some(json!({"deletedUserId": uid}))).await.map_err(audit_err)?;
    sqlx::query("DELETE FROM rust_sessions WHERE user_id=?")
        .bind(uid).execute(&state.session_db).await.map_err(db_err)?;
    crate::services::locations::emit_location_removed(&state, uid, Some("deleted"));
    Ok(ok(json!({"deleted": true, "id": uid})))
}

async fn reset_user_password(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let uid = parse_id(&id, "id")?;
    let exists = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE id=?").bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    if exists.is_none() { return Err(ApiError::not_found("User not found")); }
    let mut bytes = [0u8; 9];
    OsRng.try_fill_bytes(&mut bytes).map_err(|e| ApiError::internal(format!("rng: {e}")))?;
    let temp_password = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let hash = crate::auth::hash_password(&temp_password).await?;
    sqlx::query("UPDATE users SET password_hash=?, updated_at=? WHERE id=?")
        .bind(&hash).bind(now_iso()).bind(uid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "user.password_reset", Some("user"), Some(&uid.to_string()), None).await.map_err(audit_err)?;
    let item = get_user_row(&state.db, uid).await?.ok_or_else(|| ApiError::internal("User not found"))?;
    Ok(ok(json!({"item": item, "tempPassword": temp_password})))
}

// --- Campus ---
fn campus_row(r: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": r.try_get::<i64,_>("id").ok(),
        "name": r.try_get::<String,_>("name").ok(),
        "description": r.try_get::<Option<String>,_>("description").ok().flatten(),
        "latitude": r.try_get::<f64,_>("latitude").ok(),
        "longitude": r.try_get::<f64,_>("longitude").ok(),
        "category_id": r.try_get::<Option<i64>,_>("category_id").ok().flatten(),
        "category_name": r.try_get::<Option<String>,_>("category_name").ok().flatten(),
        "created_by": r.try_get::<Option<i64>,_>("created_by").ok().flatten(),
        "created_by_name": r.try_get::<Option<String>,_>("created_by_name").ok().flatten(),
        "is_active": r.try_get::<i64,_>("is_active").unwrap_or(0),
        "is_verified": r.try_get::<i64,_>("is_verified").unwrap_or(0),
        "icon": r.try_get::<Option<String>,_>("icon").ok().flatten(),
        "image_url": r.try_get::<Option<String>,_>("image_url").ok().flatten(),
        "metadata": r.try_get::<Option<String>,_>("metadata").ok().flatten(),
        "created_at": r.try_get::<Option<String>,_>("created_at").ok().flatten(),
        "updated_at": r.try_get::<Option<String>,_>("updated_at").ok().flatten(),
    })
}

async fn list_campus(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    match q(&params, "active").as_deref() {
        Some("all") => {}
        Some("0") | Some("false") => clauses.push("c.is_active = 0".to_string()),
        _ => clauses.push("c.is_active = 1".to_string()),
    }
    if let Some(qs) = q(&params, "q") {
        clauses.push("(c.name LIKE ? OR c.description LIKE ?)".to_string());
        let like = format!("%{}%", qs);
        binds.push(Value::String(like.clone()));
        binds.push(Value::String(like));
    }
    if let Some(cat) = q(&params, "categoryId") {
        let cid = parse_id(&cat, "categoryId")?;
        clauses.push("c.category_id = ?".to_string());
        binds.push(Value::Number(cid.into()));
    }
    if q(&params, "verifiedOnly").is_some() {
        clauses.push("c.is_verified = 1".to_string());
    }
    let limit = q_i64(&params, "limit").unwrap_or(200).clamp(1, 500);
    let offset = q_i64(&params, "offset").unwrap_or(0).max(0);
    let where_sql = if clauses.is_empty() { String::new() } else { format!("WHERE {}", clauses.join(" AND ")) };
    let sql = format!(
        "SELECT c.*, cat.name AS category_name, u.display_name AS created_by_name \
         FROM campus_locations c \
         LEFT JOIN categories cat ON cat.id = c.category_id \
         LEFT JOIN users u ON u.id = c.created_by \
         {where_sql} ORDER BY c.updated_at DESC, c.name LIMIT ? OFFSET ?"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for b in &binds { query = bind_value_query(query, b); }
    query = query.bind(limit).bind(offset);
    let rows = query.fetch_all(&state.db).await.map_err(db_err)?;
    let items: Vec<Value> = rows.iter().map(campus_row).collect();
    Ok(ok(json!({"items": items})))
}

async fn create_campus(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let name = validation::as_string(body.get("name").unwrap_or(&Value::Null), "name", true, Some(LIMITS.campusName))?
        .ok_or_else(|| ApiError::validation("name is required"))?;
    let lat = validation::validate_latitude(body.get("latitude").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("latitude is required"))?;
    let lng = validation::validate_longitude(body.get("longitude").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("longitude is required"))?;
    let description = validation::as_string(body.get("description").unwrap_or(&Value::Null), "description", false, Some(LIMITS.description))?;
    let category_id = match body.get("categoryId").or(body.get("category_id")) {
        Some(v) if !v.is_null() && !(v.is_string() && v.as_str().unwrap_or("").is_empty()) => Some(validation::validate_id(v, "categoryId")?),
        _ => None,
    };
    let icon = as_trimmed_string(body.get("icon"));
    let image_url = as_trimmed_string(body.get("imageUrl").or(body.get("image_url")));
    let is_active = validation::validate_bool(body.get("isActive").or(body.get("is_active")).unwrap_or(&Value::Null), "isActive", Some(true))?.unwrap_or(true);
    let is_verified = validation::validate_bool(body.get("isVerified").or(body.get("is_verified")).unwrap_or(&Value::Null), "isVerified", Some(false))?.unwrap_or(false);
    let metadata = match body.get("metadata") {
        Some(v) if v.is_object() || v.is_array() => Some(v.to_string()),
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        _ => None,
    };
    let now = now_iso();
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO campus_locations(name, description, latitude, longitude, category_id, created_by, is_active, is_verified, icon, image_url, metadata, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id"
    )
    .bind(&name).bind(&description).bind(lat).bind(lng).bind(category_id).bind(actor.id)
    .bind(if is_active {1i64} else {0i64}).bind(if is_verified {1i64} else {0i64})
    .bind(&icon).bind(&image_url).bind(&metadata).bind(&now).bind(&now)
    .fetch_one(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "campus.create", Some("campus_location"), Some(&id.to_string()), Some(json!({"name": name}))).await.map_err(audit_err)?;
    let item = get_campus(&state.db, id).await?.ok_or_else(|| ApiError::internal("Campus not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn get_campus(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    let row = sqlx::query(
        "SELECT c.*, cat.name AS category_name, u.display_name AS created_by_name FROM campus_locations c \
         LEFT JOIN categories cat ON cat.id = c.category_id LEFT JOIN users u ON u.id = c.created_by WHERE c.id=?"
    ).bind(id).fetch_optional(db).await.map_err(db_err)?;
    Ok(row.map(|r| campus_row(&r)))
}

async fn update_campus(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let cid = parse_id(&id, "id")?;
    let current = get_campus(&state.db, cid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Not found")); };
    let name = if body.get("name").is_some() {
        validation::as_string(body.get("name").unwrap_or(&Value::Null), "name", true, Some(LIMITS.campusName))?.ok_or_else(|| ApiError::validation("name is required"))?
    } else { current.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string() };
    let lat = if body.get("latitude").is_some() {
        validation::validate_latitude(body.get("latitude").unwrap_or(&Value::Null), true)?.ok_or_else(|| ApiError::validation("latitude is required"))?
    } else { current.get("latitude").and_then(|v| v.as_f64()).unwrap_or(0.0) };
    let lng = if body.get("longitude").is_some() {
        validation::validate_longitude(body.get("longitude").unwrap_or(&Value::Null), true)?.ok_or_else(|| ApiError::validation("longitude is required"))?
    } else { current.get("longitude").and_then(|v| v.as_f64()).unwrap_or(0.0) };
    let description = if body.get("description").is_some() { validation::as_string(body.get("description").unwrap_or(&Value::Null), "description", false, Some(LIMITS.description))? } else { current.get("description").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let category_id = if body.get("categoryId").is_some() || body.get("category_id").is_some() {
        match body.get("categoryId").or(body.get("category_id")) {
            Some(v) if !v.is_null() && !(v.is_string() && v.as_str().unwrap_or("").is_empty()) => Some(validation::validate_id(v, "categoryId")?),
            _ => None,
        }
    } else { current.get("category_id").and_then(|v| v.as_i64()) };
    let icon = if body.get("icon").is_some() { as_trimmed_string(body.get("icon")) } else { current.get("icon").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let image_url = if body.get("imageUrl").is_some() || body.get("image_url").is_some() { as_trimmed_string(body.get("imageUrl").or(body.get("image_url"))) } else { current.get("image_url").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let is_active = if body.get("isActive").is_some() || body.get("is_active").is_some() { validation::validate_bool(body.get("isActive").or(body.get("is_active")).unwrap_or(&Value::Null), "isActive", Some(true))?.unwrap_or(true) } else { current.get("is_active").and_then(|v| v.as_i64()).unwrap_or(1) != 0 };
    let is_verified = if body.get("isVerified").is_some() || body.get("is_verified").is_some() { validation::validate_bool(body.get("isVerified").or(body.get("is_verified")).unwrap_or(&Value::Null), "isVerified", Some(false))?.unwrap_or(false) } else { current.get("is_verified").and_then(|v| v.as_i64()).unwrap_or(0) != 0 };
    let metadata = if body.get("metadata").is_some() {
        match body.get("metadata") {
            Some(v) if v.is_object() || v.is_array() => Some(v.to_string()),
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            _ => None,
        }
    } else { current.get("metadata").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let now = now_iso();
    sqlx::query("UPDATE campus_locations SET name=?, description=?, latitude=?, longitude=?, category_id=?, is_active=?, is_verified=?, icon=?, image_url=?, metadata=?, updated_at=? WHERE id=?")
        .bind(&name).bind(&description).bind(lat).bind(lng).bind(category_id)
        .bind(if is_active {1i64} else {0i64}).bind(if is_verified {1i64} else {0i64})
        .bind(&icon).bind(&image_url).bind(&metadata).bind(&now).bind(cid)
        .execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "campus.update", Some("campus_location"), Some(&cid.to_string()), Some(json!({"name": name}))).await.map_err(audit_err)?;
    let item = get_campus(&state.db, cid).await?.ok_or_else(|| ApiError::internal("Campus not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn delete_campus(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let cid = parse_id(&id, "id")?;
    let current = get_campus(&state.db, cid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Not found")); };
    sqlx::query("DELETE FROM campus_locations WHERE id=?").bind(cid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "campus.remove", Some("campus_location"), Some(&cid.to_string()), Some(json!({"name": current.get("name").and_then(|v| v.as_str())}))).await.map_err(audit_err)?;
    Ok(ok(json!({"deleted": true})))
}

// --- Markers (admin) ---
fn marker_row(r: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": r.try_get::<i64,_>("id").ok(),
        "title": r.try_get::<String,_>("title").ok(),
        "description": r.try_get::<Option<String>,_>("description").ok().flatten(),
        "latitude": r.try_get::<f64,_>("latitude").ok(),
        "longitude": r.try_get::<f64,_>("longitude").ok(),
        "category_id": r.try_get::<Option<i64>,_>("category_id").ok().flatten(),
        "category_name": r.try_get::<Option<String>,_>("category_name").ok().flatten(),
        "created_by": r.try_get::<i64,_>("created_by").ok(),
        "owner_name": r.try_get::<Option<String>,_>("owner_name").ok().flatten(),
        "is_active": r.try_get::<i64,_>("is_active").unwrap_or(0),
        "created_at": r.try_get::<Option<String>,_>("created_at").ok().flatten(),
        "updated_at": r.try_get::<Option<String>,_>("updated_at").ok().flatten(),
    })
}

async fn list_markers(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    match q(&params, "active").as_deref() {
        Some("0") | Some("false") => clauses.push("m.is_active = 0".to_string()),
        Some("all") => {}
        _ => clauses.push("m.is_active = 1".to_string()),
    }
    if let Some(qs) = q(&params, "q") {
        clauses.push("(m.title LIKE ? OR m.description LIKE ?)".to_string());
        let like = format!("%{}%", qs);
        binds.push(Value::String(like.clone()));
        binds.push(Value::String(like));
    }
    if let Some(cat) = q(&params, "categoryId") {
        let cid = parse_id(&cat, "categoryId")?;
        clauses.push("m.category_id = ?".to_string());
        binds.push(Value::Number(cid.into()));
    }
    let limit = q_i64(&params, "limit").unwrap_or(200).clamp(1, 500);
    let offset = q_i64(&params, "offset").unwrap_or(0).max(0);
    let where_sql = if clauses.is_empty() { String::new() } else { format!("WHERE {}", clauses.join(" AND ")) };
    let count_sql = format!("SELECT COUNT(*) AS n FROM markers m {where_sql}");
    let mut count_q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql.as_str()));
    for b in &binds { count_q = bind_value_scalar_i64(count_q, b); }
    let total = count_q.fetch_one(&state.db).await.map_err(db_err)?;
    let sql = format!(
        "SELECT m.*, cat.name AS category_name, u.display_name AS owner_name \
         FROM markers m LEFT JOIN categories cat ON cat.id = m.category_id JOIN users u ON u.id = m.created_by \
         {where_sql} ORDER BY m.updated_at DESC LIMIT ? OFFSET ?"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for b in &binds { query = bind_value_query(query, b); }
    query = query.bind(limit).bind(offset);
    let rows = query.fetch_all(&state.db).await.map_err(db_err)?;
    let items: Vec<Value> = rows.iter().map(marker_row).collect();
    Ok(ok(json!({"markers": {"items": items, "total": total, "limit": limit, "offset": offset}})))
}

async fn get_marker_row(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    let row = sqlx::query(
        "SELECT m.*, cat.name AS category_name, u.display_name AS owner_name FROM markers m \
         LEFT JOIN categories cat ON cat.id = m.category_id JOIN users u ON u.id = m.created_by WHERE m.id=?"
    ).bind(id).fetch_optional(db).await.map_err(db_err)?;
    Ok(row.map(|r| marker_row(&r)))
}

async fn get_marker(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let mid = parse_id(&id, "markerId")?;
    let item = get_marker_row(&state.db, mid).await?;
    let Some(item) = item else { return Err(ApiError::not_found("Marker not found")); };
    Ok(ok(json!({"item": item})))
}

async fn update_marker(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let mid = parse_id(&id, "markerId")?;
    let current = get_marker_row(&state.db, mid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Marker not found")); };

    // PATCH with only isActive toggles
    if body.get("isActive").is_some() {
        let obj = body.as_object();
        let only_is_active = obj.map(|m| m.len() == 1 && m.contains_key("isActive")).unwrap_or(false);
        if only_is_active {
            let active = validation::validate_bool(body.get("isActive").unwrap_or(&Value::Null), "isActive", Some(false))?.unwrap_or(false);
            return set_marker_active(&state, mid, active, actor.id, &current).await;
        }
    }

    let lat = if body.get("latitude").is_some() {
        validation::validate_latitude(body.get("latitude").unwrap_or(&Value::Null), true)?.ok_or_else(|| ApiError::validation("Invalid coordinates"))?
    } else { current.get("latitude").and_then(|v| v.as_f64()).unwrap_or(0.0) };
    let lng = if body.get("longitude").is_some() {
        validation::validate_longitude(body.get("longitude").unwrap_or(&Value::Null), true)?.ok_or_else(|| ApiError::validation("Invalid coordinates"))?
    } else { current.get("longitude").and_then(|v| v.as_f64()).unwrap_or(0.0) };
    let title = if body.get("title").is_some() {
        validation::as_string(body.get("title").unwrap_or(&Value::Null), "title", true, Some(LIMITS.title))?.ok_or_else(|| ApiError::validation("title is required"))?
    } else { current.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string() };
    let description = if body.get("description").is_some() { as_trimmed_string(body.get("description")) } else { current.get("description").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let category_id = if body.get("categoryId").is_some() || body.get("category_id").is_some() {
        match body.get("categoryId").or(body.get("category_id")) {
            Some(v) if !v.is_null() && !(v.is_string() && v.as_str().unwrap_or("").is_empty()) => Some(validation::validate_id(v, "categoryId")?),
            _ => None,
        }
    } else { current.get("category_id").and_then(|v| v.as_i64()) };
    let is_active = if body.get("isActive").is_some() {
        validation::validate_bool(body.get("isActive").unwrap_or(&Value::Null), "isActive", Some(true))?.unwrap_or(true)
    } else { current.get("is_active").and_then(|v| v.as_i64()).unwrap_or(1) != 0 };

    let now = now_iso();
    sqlx::query("UPDATE markers SET title=?, description=?, latitude=?, longitude=?, category_id=?, is_active=?, updated_at=? WHERE id=?")
        .bind(&title).bind(&description).bind(lat).bind(lng).bind(category_id)
        .bind(if is_active {1i64} else {0i64}).bind(&now).bind(mid)
        .execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), if is_active {"marker.update"} else {"marker.disable"}, Some("marker"), Some(&mid.to_string()), Some(json!({"title": title}))).await.map_err(audit_err)?;
    let item = get_marker_row(&state.db, mid).await?.ok_or_else(|| ApiError::internal("Marker not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn set_marker_active(state: &Arc<AppState>, mid: i64, active: bool, actor_id: i64, current: &Value) -> ApiResult<Json<Value>> {
    let now = now_iso();
    sqlx::query("UPDATE markers SET is_active=?, updated_at=? WHERE id=?")
        .bind(if active {1i64} else {0i64}).bind(&now).bind(mid)
        .execute(&state.db).await.map_err(db_err)?;
    if !active {
        sqlx::query("UPDATE campus_aliases SET is_active=0 WHERE entity_type=? AND entity_id=?")
            .bind("marker").bind(mid).execute(&state.db).await.map_err(db_err)?;
    }
    audit::write(&state.db, Some(actor_id), if active {"marker.enable"} else {"marker.disable"}, Some("marker"), Some(&mid.to_string()), Some(json!({"title": current.get("title").and_then(|v| v.as_str())}))).await.map_err(audit_err)?;
    let item = get_marker_row(&state.db, mid).await?.ok_or_else(|| ApiError::internal("Marker not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn delete_marker(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let mid = parse_id(&id, "markerId")?;
    let current = get_marker_row(&state.db, mid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Marker not found")); };
    let reactivate = matches!(q(&params, "active").as_deref(), Some("1") | Some("true"));
    set_marker_active(&state, mid, reactivate, actor.id, &current).await
}

// --- Categories ---
fn category_row(r: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": r.try_get::<i64,_>("id").ok(),
        "name": r.try_get::<String,_>("name").ok(),
        "kind": r.try_get::<String,_>("kind").ok(),
        "is_active": r.try_get::<i64,_>("is_active").unwrap_or(0),
        "icon": r.try_get::<Option<String>,_>("icon").ok().flatten(),
        "colour": r.try_get::<Option<String>,_>("colour").ok().flatten(),
        "sort_order": r.try_get::<i64,_>("sort_order").unwrap_or(0),
    })
}

async fn list_categories(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let mut clauses: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if let Some(kind) = q(&params, "kind") {
        clauses.push("kind = ?".to_string());
        binds.push(Value::String(kind));
    }
    match q(&params, "active").as_deref() {
        Some("all") | Some("0") | Some("false") => {}
        _ => clauses.push("is_active = 1".to_string()),
    }
    let where_sql = if clauses.is_empty() { String::new() } else { format!("WHERE {}", clauses.join(" AND ")) };
    let sql = format!("SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories {where_sql} ORDER BY sort_order, name");
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for b in &binds { query = bind_value_query(query, b); }
    let rows = query.fetch_all(&state.db).await.map_err(db_err)?;
    let items: Vec<Value> = rows.iter().map(category_row).collect();
    Ok(ok(json!({"items": items})))
}

async fn create_category(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let name = validation::as_string(body.get("name").unwrap_or(&Value::Null), "name", true, Some(LIMITS.categoryName))?
        .ok_or_else(|| ApiError::validation("name is required"))?;
    let kind = as_trimmed_string(body.get("kind")).unwrap_or_default();
    if kind != "campus" && kind != "marker" { return Err(ApiError::validation("kind must be campus or marker")); }
    let is_active = validation::validate_bool(body.get("isActive").or(body.get("is_active")).unwrap_or(&Value::Null), "isActive", Some(true))?.unwrap_or(true);
    let icon = as_trimmed_string(body.get("icon"));
    let colour = as_trimmed_string(body.get("colour")).or_else(|| as_trimmed_string(body.get("color")));
    let sort_order = body.get("sortOrder").or(body.get("sort_order")).and_then(|v| v.as_i64()).unwrap_or(0);
    let res = sqlx::query(
        "INSERT INTO categories(name, kind, is_active, icon, colour, sort_order) VALUES (?,?,?,?,?,?)"
    ).bind(&name).bind(&kind).bind(if is_active {1i64} else {0i64}).bind(&icon).bind(&colour).bind(sort_order)
    .execute(&state.db).await;
    let id = match res {
        Ok(r) => r.last_insert_rowid(),
        Err(e) => {
            if e.to_string().to_lowercase().contains("unique") { return Err(ApiError::conflict("Category already exists")); }
            return Err(db_err(e));
        }
    };
    audit::write(&state.db, Some(actor.id), "category.create", Some("category"), Some(&id.to_string()), Some(json!({"name": name, "kind": kind}))).await.map_err(audit_err)?;
    let row = sqlx::query("SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories WHERE id=?").bind(id).fetch_one(&state.db).await.map_err(db_err)?;
    Ok(ok(json!({"item": category_row(&row)})))
}

async fn update_category(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let cid = parse_id(&id, "id")?;
    let row = sqlx::query("SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories WHERE id=?").bind(cid).fetch_optional(&state.db).await.map_err(db_err)?;
    let Some(row) = row else { return Err(ApiError::not_found("Not found")); };
    let current = category_row(&row);
    let name = if body.get("name").is_some() { validation::as_string(body.get("name").unwrap_or(&Value::Null), "name", true, Some(LIMITS.categoryName))?.ok_or_else(|| ApiError::validation("name is required"))? } else { current.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string() };
    let kind = if body.get("kind").is_some() { as_trimmed_string(body.get("kind")).unwrap_or_default() } else { current.get("kind").and_then(|v| v.as_str()).unwrap_or("campus").to_string() };
    if kind != "campus" && kind != "marker" { return Err(ApiError::validation("kind must be campus or marker")); }
    let is_active = if body.get("isActive").is_some() || body.get("is_active").is_some() { validation::validate_bool(body.get("isActive").or(body.get("is_active")).unwrap_or(&Value::Null), "isActive", Some(true))?.unwrap_or(true) } else { current.get("is_active").and_then(|v| v.as_i64()).unwrap_or(1) != 0 };
    let icon = if body.get("icon").is_some() { as_trimmed_string(body.get("icon")) } else { current.get("icon").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let colour = if body.get("colour").is_some() || body.get("color").is_some() { as_trimmed_string(body.get("colour")).or_else(|| as_trimmed_string(body.get("color"))) } else { current.get("colour").and_then(|v| v.as_str()).map(|s| s.to_string()) };
    let sort_order = if body.get("sortOrder").is_some() || body.get("sort_order").is_some() { body.get("sortOrder").or(body.get("sort_order")).and_then(|v| v.as_i64()).unwrap_or(0) } else { current.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(0) };
    let res = sqlx::query("UPDATE categories SET name=?, kind=?, is_active=?, icon=?, colour=?, sort_order=? WHERE id=?")
        .bind(&name).bind(&kind).bind(if is_active {1i64} else {0i64}).bind(&icon).bind(&colour).bind(sort_order).bind(cid)
        .execute(&state.db).await;
    if let Err(e) = res {
        if e.to_string().to_lowercase().contains("unique") { return Err(ApiError::conflict("Category already exists")); }
        return Err(db_err(e));
    }
    audit::write(&state.db, Some(actor.id), "category.update", Some("category"), Some(&cid.to_string()), Some(json!({"name": name, "kind": kind}))).await.map_err(audit_err)?;
    let row = sqlx::query("SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories WHERE id=?").bind(cid).fetch_one(&state.db).await.map_err(db_err)?;
    Ok(ok(json!({"item": category_row(&row)})))
}

async fn delete_category(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let cid = parse_id(&id, "id")?;
    let row = sqlx::query("SELECT id, name, kind, is_active, icon, colour, sort_order FROM categories WHERE id=?").bind(cid).fetch_optional(&state.db).await.map_err(db_err)?;
    let Some(row) = row else { return Err(ApiError::not_found("Not found")); };
    let cur = category_row(&row);
    // reassignTo ignored (per spec)
    let res = sqlx::query("DELETE FROM categories WHERE id=?").bind(cid).execute(&state.db).await;
    if let Err(e) = res {
        if e.to_string().to_lowercase().contains("foreign") || e.to_string().to_lowercase().contains("constraint") {
            return Err(ApiError::conflict("Category is in use"));
        }
        return Err(db_err(e));
    }
    audit::write(&state.db, Some(actor.id), "category.remove", Some("category"), Some(&cid.to_string()), Some(json!({"name": cur.get("name"), "kind": cur.get("kind")}))).await.map_err(audit_err)?;
    Ok(ok(json!({"deleted": true})))
}

// --- Audit ---
async fn list_audit(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let data = audit::list(&state.db, &params).await?;
    // Node: ok(res, { items: await svc.listAudit(...) }) and listAudit returns audit.list() => {items}
    Ok(ok(json!({ "items": data })))
}

// --- Locations (admin) ---
async fn location_aggregate(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let now = now_iso();
    let cutoff = cutoff_iso();
    let total_users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM users").fetch_one(&state.db).await.map_err(db_err)?;
    let active_users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM users WHERE is_active=1").fetch_one(&state.db).await.map_err(db_err)?;
    let sharing_users: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM sharing_preferences WHERE is_sharing=1").fetch_one(&state.db).await.map_err(db_err)?;
    let live_points: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM live_locations").fetch_one(&state.db).await.map_err(db_err)?;
    let stale_points: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM live_locations WHERE recorded_at <= ?").bind(&cutoff).fetch_one(&state.db).await.map_err(db_err)?;
    let expired_points: i64 = sqlx::query_scalar("SELECT COUNT(*) AS n FROM live_locations WHERE expires_at IS NOT NULL AND expires_at <= ?").bind(&now).fetch_one(&state.db).await.map_err(db_err)?;
    let by_audience_rows = sqlx::query("SELECT audience, COUNT(*) AS count FROM sharing_preferences WHERE is_sharing=1 GROUP BY audience ORDER BY audience")
        .fetch_all(&state.db).await.map_err(db_err)?;
    let by_audience: Vec<Value> = by_audience_rows.into_iter().map(|r| json!({"audience": r.try_get::<String,_>("audience").ok(), "count": r.try_get::<i64,_>("count").unwrap_or(0)})).collect();
    let by_role_rows = sqlx::query("SELECT r.name AS role, COUNT(l.user_id) AS count FROM live_locations l JOIN users u ON u.id=l.user_id JOIN roles r ON r.id=u.role_id GROUP BY r.id, r.name ORDER BY r.name")
        .fetch_all(&state.db).await.map_err(db_err)?;
    let by_role: Vec<Value> = by_role_rows.into_iter().map(|r| json!({"role": r.try_get::<String,_>("role").ok(), "count": r.try_get::<i64,_>("count").unwrap_or(0)})).collect();
    Ok(ok(json!({
        "totalUsers": total_users,
        "activeUsers": active_users,
        "sharingUsers": sharing_users,
        "notSharingUsers": (total_users - sharing_users).max(0),
        "livePoints": live_points,
        "stalePoints": stale_points,
        "expiredPoints": expired_points,
        "byAudience": by_audience,
        "byRole": by_role,
        "staleAfterMs": STALE_AFTER_MS,
        "generatedAt": now
    })))
}

async fn location_lookup(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(user_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let reason = q(&params, "reason").unwrap_or_default();
    let reason = reason.trim().to_string();
    if reason.is_empty() {
        return Err(ApiError::validation("reason is required for individual location lookup"));
    }
    if reason.chars().count() > LIMITS.reason as usize {
        return Err(ApiError::validation("reason is too long"));
    }
    let uid = parse_id(&user_id, "userId")?;
    let user = get_user_row(&state.db, uid).await?;
    let Some(user) = user else { return Err(ApiError::not_found("User not found")); };
    let prefs = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id=?").bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    let prefs = prefs.map(|r| {
        json!({
            "user_id": r.try_get::<i64,_>("user_id").ok(),
            "is_sharing": r.try_get::<i64,_>("is_sharing").unwrap_or(0),
            "audience": r.try_get::<String,_>("audience").ok(),
            "expires_at": r.try_get::<Option<String>,_>("expires_at").ok().flatten(),
            "updated_at": r.try_get::<Option<String>,_>("updated_at").ok().flatten(),
        })
    });
    let loc = sqlx::query("SELECT * FROM live_locations WHERE user_id=?").bind(uid).fetch_optional(&state.db).await.map_err(db_err)?;
    let location = loc.map(|r| json!({
        "latitude": r.try_get::<f64,_>("latitude").ok(),
        "longitude": r.try_get::<f64,_>("longitude").ok(),
        "accuracy": r.try_get::<Option<f64>,_>("accuracy").ok().flatten(),
        "recorded_at": r.try_get::<Option<String>,_>("recorded_at").ok().flatten(),
        "expires_at": r.try_get::<Option<String>,_>("expires_at").ok().flatten(),
    }));
    audit::write(&state.db, Some(actor.id), "location.admin_lookup", Some("user"), Some(&uid.to_string()), Some(json!({"reason": reason}))).await.map_err(audit_err)?;
    Ok(ok(json!({
        "item": {
            "user": {
                "id": user.get("id"),
                "email": user.get("email"),
                "display_name": user.get("display_name"),
                "role": user.get("role"),
                "is_active": user.get("is_active"),
            },
            "prefs": prefs,
            "location": location,
            "lookedUpAt": now_iso(),
        }
    })))
}

// --- Settings (map_settings table, matches Node settings service) ---
fn default_settings() -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let defaults = [
        ("map.center_lat", "22.4966"),
        ("map.center_lng", "91.7214"),
        ("map.zoom", "16"),
        ("map.max_zoom", "19"),
        ("map.bounds_sw_lat", ""),
        ("map.bounds_sw_lng", ""),
        ("map.bounds_ne_lat", ""),
        ("map.bounds_ne_lng", ""),
        ("map.bounds_strict", "0"),
        ("map.tile_url", "https://tile.openstreetmap.org/{z}/{x}/{y}.png"),
        ("map.tile_attribution", "&copy; <a href=\"https://www.openstreetmap.org/copyright\" target=\"_blank\" rel=\"noopener\">OpenStreetMap</a> contributors"),
        ("routing.enabled", "0"),
        ("routing.provider", "osrm"),
        ("search.debounce_ms", "250"),
        ("search.max_results", "50"),
    ];
    for (k,v) in defaults { m.insert(k.to_string(), Value::String(v.to_string())); }
    m
}

async fn all_settings(db: &SqlitePool) -> ApiResult<Value> {
    let mut out = default_settings();
    let rows = sqlx::query("SELECT key, value FROM map_settings").fetch_all(db).await.map_err(db_err)?;
    for r in rows {
        let key: String = r.try_get("key").unwrap_or_default();
        let value: String = r.try_get("value").unwrap_or_default();
        out.insert(key, Value::String(value));
    }
    Ok(Value::Object(out))
}

async fn get_setting_value(db: &SqlitePool, key: &str) -> ApiResult<Value> {
    let row = sqlx::query("SELECT value FROM map_settings WHERE key = ?").bind(key).fetch_optional(db).await.map_err(db_err)?;
    if let Some(r) = row {
        let value: String = r.try_get("value").unwrap_or_default();
        return Ok(Value::String(value));
    }
    let defaults = default_settings();
    Ok(defaults.get(key).cloned().unwrap_or(Value::Null))
}

async fn set_setting_value(db: &SqlitePool, key: &str, value: &str, user_id: i64) -> ApiResult<Value> {
    let now = now_iso();
    sqlx::query(
        "INSERT INTO map_settings(key, value, updated_at, updated_by) VALUES (?, ?, ?, ?) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at, updated_by=excluded.updated_by"
    ).bind(key).bind(value).bind(&now).bind(user_id).execute(db).await.map_err(db_err)?;
    get_setting_value(db, key).await
}

async fn list_settings(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let settings = all_settings(&state.db).await?;
    Ok(ok(json!({"settings": settings})))
}

async fn get_setting(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(key): Path<String>,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let value = get_setting_value(&state.db, &key).await?;
    Ok(ok(json!({"setting": {"key": key, "value": value}})))
}

async fn put_setting(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(key): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let k = key.trim().to_string();
    if k.is_empty() || k.len() > 120 { return Err(ApiError::validation("key is required")); }
    let raw_value = body.get("value").cloned().unwrap_or(Value::Null);
    let stored = match &raw_value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Object(_) | Value::Array(_) => raw_value.to_string(),
        other => other.to_string(),
    };
    let result = set_setting_value(&state.db, &k, &stored, actor.id).await?;
    audit::write(&state.db, Some(actor.id), "setting.update", Some("setting"), Some(&k), None).await.map_err(audit_err)?;
    Ok(ok(json!({"setting": {"key": k, "value": result}})))
}

// --- Notices (admin) ---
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

async fn get_notice(db: &SqlitePool, id: i64) -> ApiResult<Option<Value>> {
    let row = sqlx::query("SELECT id, title, body, is_active, created_at, updated_at FROM notices WHERE id=?")
        .bind(id).fetch_optional(db).await.map_err(db_err)?;
    Ok(row.map(|r| notice_row(&r)))
}

async fn list_notices(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let rows = sqlx::query("SELECT id, title, body, is_active, created_at, updated_at FROM notices ORDER BY created_at DESC, id DESC")
        .fetch_all(&state.db).await.map_err(db_err)?;
    let items: Vec<Value> = rows.iter().map(notice_row).collect();
    Ok(ok(json!({"items": items})))
}

async fn create_notice(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let title = validation::as_string(body.get("title").unwrap_or(&Value::Null), "title", true, Some(LIMITS.title))?
        .ok_or_else(|| ApiError::validation("title is required"))?;
    let notice_body = validation::as_string(body.get("body").unwrap_or(&Value::Null), "body", true, Some(LIMITS.description))?
        .ok_or_else(|| ApiError::validation("body is required"))?;
    let now = now_iso();
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO notices(title, body, is_active, created_by, created_at, updated_at) VALUES (?, ?, 1, ?, ?, ?) RETURNING id"
    )
    .bind(&title).bind(&notice_body).bind(actor.id).bind(&now).bind(&now)
    .fetch_one(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "notice.create", Some("notice"), Some(&id.to_string()), Some(json!({"title": title}))).await.map_err(audit_err)?;
    let item = get_notice(&state.db, id).await?.ok_or_else(|| ApiError::internal("Notice not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn update_notice(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let nid = parse_id(&id, "id")?;
    let current = get_notice(&state.db, nid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Notice not found")); };
    let title = if body.get("title").is_some() {
        validation::as_string(body.get("title").unwrap_or(&Value::Null), "title", true, Some(LIMITS.title))?.ok_or_else(|| ApiError::validation("title is required"))?
    } else { current.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string() };
    let notice_body = if body.get("body").is_some() {
        validation::as_string(body.get("body").unwrap_or(&Value::Null), "body", true, Some(LIMITS.description))?.ok_or_else(|| ApiError::validation("body is required"))?
    } else { current.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string() };
    let current_active = current.get("is_active").and_then(|v| v.as_i64()).unwrap_or(1) != 0;
    let is_active = if body.get("isActive").is_some() || body.get("is_active").is_some() {
        validation::validate_bool(body.get("isActive").or(body.get("is_active")).unwrap_or(&Value::Null), "isActive", Some(current_active))?.unwrap_or(current_active)
    } else { current_active };
    let now = now_iso();
    sqlx::query("UPDATE notices SET title=?, body=?, is_active=?, updated_at=? WHERE id=?")
        .bind(&title).bind(&notice_body).bind(if is_active {1i64} else {0i64}).bind(&now).bind(nid)
        .execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "notice.update", Some("notice"), Some(&nid.to_string()), Some(json!({"title": title}))).await.map_err(audit_err)?;
    let item = get_notice(&state.db, nid).await?.ok_or_else(|| ApiError::internal("Notice not found"))?;
    Ok(ok(json!({"item": item})))
}

async fn delete_notice(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let actor = admin(&ext)?;
    let nid = parse_id(&id, "id")?;
    let current = get_notice(&state.db, nid).await?;
    let Some(current) = current else { return Err(ApiError::not_found("Notice not found")); };
    sqlx::query("DELETE FROM notices WHERE id=?").bind(nid).execute(&state.db).await.map_err(db_err)?;
    audit::write(&state.db, Some(actor.id), "notice.delete", Some("notice"), Some(&nid.to_string()), Some(json!({"title": current.get("title").and_then(|v| v.as_str())}))).await.map_err(audit_err)?;
    Ok(ok(json!({"deleted": true})))
}

// --- System health ---
async fn system_health(
    State(state): State<Arc<AppState>>,
    ext: Extensions,
) -> ApiResult<Json<Value>> {
    let _ = admin(&ext)?;
    let started = std::time::Instant::now();
    let mut db_status = "up";
    let latency_ms = match sqlx::query_scalar::<_, i64>("SELECT 1").fetch_one(&state.db).await {
        Ok(_) => Some(started.elapsed().as_millis() as i64),
        Err(_) => { db_status = "down"; None }
    };
    let db_size = fs::metadata(&state.config.database_path).map(|m| m.len() as i64).unwrap_or(0);
    let socket_clients = state.io.get().map(|io| io.sockets().len() as i64).unwrap_or(0);
    let version = fs::read_to_string(state.config.root.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("version").and_then(|vv| vv.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "0.1.0".to_string());
    // uptime/memory: best-effort (zeros ok on Windows per spec)
    let uptime_seconds: i64 = 0; // process uptime not tracked; keep stable
    let (rss_mb, heap_used_mb) = (0i64, 0i64);
    Ok(ok(json!({"health": {
        "status": if db_status == "up" { "ok" } else { "degraded" },
        "db": { "status": db_status, "latencyMs": latency_ms },
        "socket": { "status": if state.io.get().is_some() { "up" } else { "down" }, "clients": socket_clients },
        "uptimeSeconds": uptime_seconds,
        "version": version,
        "lastBackup": null,
        "checkedAt": now_iso(),
        "memory": { "rssMb": rss_mb, "heapUsedMb": heap_used_mb },
        "databaseSizeBytes": db_size,
    }})))
}


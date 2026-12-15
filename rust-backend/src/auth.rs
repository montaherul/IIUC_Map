//! Session authentication, ported from `src/middleware/auth.js` and
//! `src/modules/auth/service.js`.
//!
//! Sessions live in the separate `sessions` SQLite database, keyed by a random
//! 32-byte token. The middleware only *attaches* a user — handlers decide
//! whether a request is authenticated by calling [`require_auth`] / [`require_role`].

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{header, Extensions},
    middleware::Next,
    response::Response,
};
use base64::Engine;
use rand::{rngs::OsRng, TryRngCore};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{sqlite::SqlitePool, Row};
use time::OffsetDateTime;

use crate::{
    config::Config,
    error::{ApiError, ApiResult},
    state::AppState,
};

/// The user shape attached to authenticated requests (`req.user` in Node).
#[derive(Clone, Debug, Serialize)]
pub struct CurrentUser {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub is_active: bool,
    pub approval_status: String,
}

/// A full user row, including the bcrypt hash, for login / admin queries.
#[derive(Clone, Debug, Serialize)]
pub struct UserRecord {
    pub id: i64,
    pub email: String,
    pub password_hash: String,
    pub display_name: String,
    pub role: String,
    pub is_active: bool,
    pub approval_status: String,
}

impl UserRecord {
    pub fn to_current_user(&self) -> CurrentUser {
        CurrentUser {
            id: self.id,
            email: self.email.clone(),
            display_name: self.display_name.clone(),
            role: self.role.clone(),
            is_active: self.is_active,
            approval_status: self.approval_status.clone(),
        }
    }

    /// `{ id, email, display_name, role, is_active, approval_status }` — the
    /// safe projection used by every auth response.
    pub fn safe(&self) -> Value {
        let user = self.to_current_user();
        safe_user(&user)
    }
}

/// `{ id, email, display_name, role, is_active, approval_status }`, with an
/// `approval_status` fallback of `approved` as in `safeUser()`.
pub fn safe_user(user: &CurrentUser) -> Value {
    json!({
        "id": user.id,
        "email": user.email,
        "display_name": user.display_name,
        "role": user.role,
        "is_active": user.is_active,
        "approval_status": user.approval_status,
    })
}

const USER_SELECT: &str = "SELECT u.id, u.email, u.password_hash, u.display_name, \
     r.name AS role, u.is_active, u.approval_status \
     FROM users u JOIN roles r ON r.id = u.role_id";

fn map_user_row(row: &sqlx::sqlite::SqliteRow) -> Result<UserRecord, sqlx::Error> {
    let approval: Option<String> = row.try_get("approval_status")?;
    Ok(UserRecord {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        password_hash: row.try_get("password_hash")?,
        display_name: row.try_get("display_name")?,
        role: row.try_get("role")?,
        is_active: row.try_get::<i64, _>("is_active")? != 0,
        approval_status: approval
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "approved".to_string()),
    })
}

fn db_error(state: &AppState, error: sqlx::Error) -> ApiError {
    ApiError::from_db(error, state.config.node_env == "development")
}

/// ISO-8601 UTC timestamp with milliseconds, e.g. `2026-01-02T03:04:05.678Z`.
fn iso_now() -> String {
    format_iso(OffsetDateTime::now_utc())
}

fn iso_after(seconds: i64) -> String {
    format_iso(
        OffsetDateTime::now_utc()
            + time::Duration::seconds(seconds),
    )
}

fn format_iso(datetime: OffsetDateTime) -> String {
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

/// Lexicographic comparison works because all stored timestamps use the same
/// fixed-width `YYYY-MM-DDTHH:MM:SS.mmmZ` format.
fn session_is_live(expires_at: &str) -> bool {
    expires_at > iso_now().as_str()
}

/// Find the named cookie in a raw `Cookie` header value.
fn cookie_value_from_str(raw: &str, name: &str) -> Option<String> {
    for pair in raw.split(';') {
        if let Some((key, value)) = pair.trim().split_once('=') {
            if key == name {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

async fn ensure_session_table(state: &AppState) -> Result<(), sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS rust_sessions (\
             id TEXT PRIMARY KEY, \
             user_id INTEGER NOT NULL, \
             expires_at TEXT NOT NULL, \
             created_at TEXT NOT NULL\
         )",
    )
    .execute(&state.session_db)
    .await
    .map(|_| ())
}

/// Shared lookup used by both the HTTP middleware and socket handshake.
async fn lookup_session_user(state: &Arc<AppState>, cookie_header: &str) -> Option<CurrentUser> {
    let token = cookie_value_from_str(cookie_header, &state.config.session_cookie_name)?;
    ensure_session_table(state).await.ok()?;

    let session = sqlx::query("SELECT user_id, expires_at FROM rust_sessions WHERE id = ?")
        .bind(token)
        .fetch_optional(&state.session_db)
        .await
        .ok()??;
    let user_id: i64 = session.try_get("user_id").ok()?;
    let expires_at: String = session.try_get("expires_at").ok()?;
    if !session_is_live(&expires_at) {
        return None;
    }

    get_session_user(&state.db, user_id)
        .await
        .ok()?
        .map(|user| user.to_current_user())
}

/// Axum `from_fn` middleware: attach a user when a valid session cookie is
/// present. Never rejects a request and never short-circuits the handler.
pub async fn load_user_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let cookie_header = req
        .headers()
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    if let Some(header_value) = cookie_header {
        if let Some(user) = lookup_session_user(&state, &header_value).await {
            req.extensions_mut().insert(user);
        }
    }

    Ok(next.run(req).await)
}

/// `assertAuthenticated(req.user)` → 401 `UNAUTHORIZED`.
pub fn require_auth(ext: &Extensions) -> ApiResult<CurrentUser> {
    ext.get::<CurrentUser>()
        .cloned()
        .ok_or_else(ApiError::unauthorized)
}

/// `assertRoleIn(req.user, roles)` → 403 `FORBIDDEN`.
pub fn require_role(ext: &Extensions, roles: &[&str]) -> ApiResult<CurrentUser> {
    let user = require_auth(ext)?;
    if roles.contains(&user.role.as_str()) {
        Ok(user)
    } else {
        Err(ApiError::forbidden())
    }
}

/// Create an 8-hour session and return the random base64url token.
pub async fn create_session(state: &Arc<AppState>, user_id: i64) -> ApiResult<String> {
    let mut bytes = [0u8; 32];
    OsRng.try_fill_bytes(&mut bytes).map_err(|e| ApiError::internal(format!("rng: {e}")))?;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);

    ensure_session_table(state)
        .await
        .map_err(|error| db_error(state, error))?;

    let expires_at = iso_after(8 * 60 * 60);
    let created_at = iso_now();
    sqlx::query("INSERT INTO rust_sessions (id, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)")
        .bind(&token)
        .bind(user_id)
        .bind(&expires_at)
        .bind(&created_at)
        .execute(&state.session_db)
        .await
        .map_err(|error| db_error(state, error))?;
    Ok(token)
}

/// Delete a session row (logout). Deleting an unknown token is a no-op.
pub async fn destroy_session(state: &Arc<AppState>, token: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM rust_sessions WHERE id = ?")
        .bind(token)
        .execute(&state.session_db)
        .await
        .map_err(|error| db_error(state, error))?;
    Ok(())
}

/// Delete every session for `user_id` except `current_token` (all of them
/// when no current token is supplied, e.g. a password change without a cookie).
pub async fn destroy_other_sessions(
    state: &Arc<AppState>,
    user_id: i64,
    current_token: Option<&str>,
) -> ApiResult<()> {
    ensure_session_table(state)
        .await
        .map_err(|error| db_error(state, error))?;
    match current_token {
        Some(token) => {
            sqlx::query("DELETE FROM rust_sessions WHERE user_id = ? AND id <> ?")
                .bind(user_id)
                .bind(token)
                .execute(&state.session_db)
                .await
                .map_err(|error| db_error(state, error))?;
        }
        None => {
            sqlx::query("DELETE FROM rust_sessions WHERE user_id = ?")
                .bind(user_id)
                .execute(&state.session_db)
                .await
                .map_err(|error| db_error(state, error))?;
        }
    }
    Ok(())
}

/// `UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?`.
pub async fn update_user_password_hash(
    db: &SqlitePool,
    user_id: i64,
    password_hash: &str,
    now: &str,
) -> ApiResult<()> {
    sqlx::query("UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?")
        .bind(password_hash)
        .bind(now)
        .bind(user_id)
        .execute(db)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(())
}

/// Build a full `Set-Cookie` value, matching `express-session`'s cookie config.
pub fn build_cookie(config: &Config, token: &str, clear: bool) -> String {
    let max_age = if clear { 0 } else { 8 * 60 * 60 };
    let mut value = format!(
        "{}={}; Path=/; HttpOnly; SameSite={}; Max-Age={}",
        config.session_cookie_name, token, config.cookie_same_site, max_age
    );
    if config.cookie_secure {
        value.push_str("; Secure");
    }
    if let Some(domain) = config.cookie_domain.as_deref().filter(|d| !d.is_empty()) {
        value.push_str(&format!("; Domain={domain}"));
    }
    value
}

/// Socket.IO handshake helper — the same session lookup as the HTTP middleware.
pub async fn user_from_cookie(state: &Arc<AppState>, cookie_header: &str) -> Option<CurrentUser> {
    lookup_session_user(state, cookie_header).await
}

/// `findUserByEmail(email)` — normalizes the address and returns the joined
/// user+role row (including `password_hash`) when it exists.
pub async fn find_user_by_email(db: &SqlitePool, email: &str) -> ApiResult<Option<UserRecord>> {
    let normalized = match crate::validation::normalize_email(&Value::String(email.to_string()), false)? {
        Some(value) => value,
        None => return Ok(None),
    };
    let sql = format!("{USER_SELECT} WHERE lower(u.email) = ?");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(normalized)
        .fetch_optional(db)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?
        .map(|row| map_user_row(&row))
        .transpose()
        .map_err(|error| ApiError::internal(error.to_string()))
}

/// `getSessionUser(userId)` — re-read a user for `/me` after a write.
pub async fn get_session_user(db: &SqlitePool, user_id: i64) -> ApiResult<Option<UserRecord>> {
    let sql = format!("{USER_SELECT} WHERE u.id = ?");
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?
        .map(|row| map_user_row(&row))
        .transpose()
        .map_err(|error| ApiError::internal(error.to_string()))
}

/// `SELECT id FROM roles WHERE name = ?` for registration.
pub async fn role_id_by_name(db: &SqlitePool, name: &str) -> ApiResult<Option<i64>> {
    sqlx::query_scalar("SELECT id FROM roles WHERE name = ?")
        .bind(name)
        .fetch_optional(db)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))
}

/// Insert a new (inactive / pending) user and return its id.
pub async fn insert_user(
    db: &SqlitePool,
    email: &str,
    password_hash: &str,
    display_name: &str,
    role_id: i64,
    now: &str,
) -> ApiResult<i64> {
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO users(email, password_hash, display_name, role_id, is_active, \
         approval_status, created_at, updated_at) VALUES (?, ?, ?, ?, 0, 'pending', ?, ?) \
         RETURNING id",
    )
    .bind(email)
    .bind(password_hash)
    .bind(display_name)
    .bind(role_id)
    .bind(now)
    .bind(now)
    .fetch_one(db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(id)
}

/// Create the `sharing_preferences` row used by the location module.
pub async fn insert_sharing_preferences(
    db: &SqlitePool,
    user_id: i64,
    now: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO sharing_preferences(user_id, is_sharing, audience, updated_at) \
         VALUES (?, 0, 'none', ?)",
    )
    .bind(user_id)
    .bind(now)
    .execute(db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(())
}

/// `bcrypt.hash(password, 12)` off the async runtime.
pub async fn hash_password(password: &str) -> ApiResult<String> {
    let owned = password.to_string();
    tokio::task::spawn_blocking(move || bcrypt::hash(owned.as_str(), 12))
        .await
        .map_err(|error| ApiError::internal(format!("bcrypt hashing task failed: {error}")))?
        .map_err(|error| ApiError::internal(format!("failed to hash password: {error}")))
}

/// `bcrypt.compare(password, hash)` via `bcrypt::verify` (supports the `$2b$`
/// hashes written by Node, at both cost 10 and 12).
pub async fn verify_password(password: &str, hash: &str) -> ApiResult<bool> {
    let password = password.to_string();
    let hash = hash.to_string();
    tokio::task::spawn_blocking(move || bcrypt::verify(password.as_str(), hash.as_str()))
        .await
        .map_err(|error| ApiError::internal(format!("bcrypt verification task failed: {error}")))?
        .map_err(|error| ApiError::internal(format!("failed to verify password: {error}")))
}

/// Current ISO timestamp, exported for route modules that write `created_at`.
pub fn now_iso() -> String {
    iso_now()
}

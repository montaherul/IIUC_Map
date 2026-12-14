//! Audit-log service, ported from `src/modules/audit/service.js`.
//!
//! [`write`] is the single append entry point used by every REST route. Its
//! `details` argument is redacted before being stored, exactly like the Node
//! `safeJson()` helper. [`list`] backs `GET /api/v1/audit`.

use std::collections::HashMap;

use anyhow::Result;
use serde_json::{json, Map, Value};
use sqlx::{
    sqlite::{SqliteArguments, SqlitePool},
    Arguments,
};

use crate::{
    auth::now_iso,
    error::{ApiError, ApiResult},
};

/// `password|cookie|token|authorization|session|latitude|longitude|accuracy|coords`
const SENSITIVE_KEY_PARTS: &[&str] = &[
    "password",
    "cookie",
    "token",
    "authorization",
    "session",
    "latitude",
    "longitude",
    "accuracy",
    "coords",
];

fn sensitive_key(key: &str) -> bool {
    let lower = key.to_lowercase();
    SENSITIVE_KEY_PARTS
        .iter()
        .any(|part| lower.contains(part))
}

/// Slice a string the way JavaScript's `String.prototype.slice(0, max)` does:
/// by UTF-16 code units, never splitting a surrogate pair.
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

/// The JSON-replacer callback used by Node's `safeJson`. It runs on every
/// object key, recursively; a matched key is replaced instead of traversed.
fn redact(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut redacted = Map::with_capacity(map.len());
            for (key, value) in map {
                if sensitive_key(&key) {
                    redacted.insert(key, Value::String("[redacted]".to_string()));
                } else {
                    redacted.insert(key, redact(value));
                }
            }
            Value::Object(redacted)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(redact).collect()),
        other => other,
    }
}

/// `safeJson(details)` — strings are stored verbatim (truncated only), objects
/// are redacted and serialized, `null` becomes a SQL NULL.
fn safe_json(details: Option<&Value>) -> Option<String> {
    let details = details?;
    match details {
        Value::Null => None,
        Value::String(text) => Some(truncate_utf16(text.clone(), 4_000)),
        other => match serde_json::to_string(&redact(other.clone())) {
            Ok(text) => Some(truncate_utf16(text, 4_000)),
            Err(_) => Some("[unserializable]".to_string()),
        },
    }
}

/// Append one row to `audit_logs`. Sensitive detail keys are replaced with
/// `"[redacted]"` before serialization.
pub async fn write(
    db: &SqlitePool,
    actor: Option<i64>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    details: Option<Value>,
) -> Result<()> {
    let action = truncate_utf16(action.trim().to_string(), 120);
    let target_type = target_type.map(|value| truncate_utf16(value.trim().to_string(), 120));
    let target_id = target_id.map(|value| truncate_utf16(value.trim().to_string(), 120));

    sqlx::query(
        "INSERT INTO audit_logs(actor_user_id, action, target_type, target_id, details, created_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(actor)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(safe_json(details.as_ref()))
    .bind(now_iso())
    .execute(db)
    .await?;

    Ok(())
}

#[derive(sqlx::FromRow)]
struct AuditRow {
    id: i64,
    actor_user_id: Option<i64>,
    action: String,
    target_type: Option<String>,
    target_id: Option<String>,
    details: Option<String>,
    created_at: String,
    actor_name: Option<String>,
    actor_email: Option<String>,
}

/// `Number(value)` for query-string values; `NaN`, `Infinity` and absent
/// parameters behave like JavaScript's falsy/NaN cases.
fn number_param(value: Option<&String>) -> Option<f64> {
    value
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|number| number.is_finite())
}

/// `list(query)` — filtered, newest-first audit rows with actor name/email.
pub async fn list(db: &SqlitePool, params: &HashMap<String, String>) -> ApiResult<Value> {
    let mut clauses: Vec<&str> = Vec::new();
    let mut args = SqliteArguments::default();

    if let Some(actor) = number_param(params.get("actorUserId")) {
        clauses.push("a.actor_user_id = ?");
        args.add(actor as i64)
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    if let Some(action) = params.get("action").filter(|value| !value.is_empty()) {
        clauses.push("a.action = ?");
        args.add(truncate_utf16(action.clone(), 120))
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    if let Some(target_type) = params.get("targetType").filter(|value| !value.is_empty()) {
        clauses.push("a.target_type = ?");
        args.add(truncate_utf16(target_type.clone(), 120))
            .map_err(|error| ApiError::internal(error.to_string()))?;
    }
    if let Some(query) = params.get("q").filter(|value| !value.is_empty()) {
        let like = format!("%{}%", truncate_utf16(query.clone(), 200));
        clauses.push(
            "(a.action LIKE ? OR a.target_type LIKE ? OR a.target_id LIKE ? OR a.details LIKE ?)",
        );
        for _ in 0..4 {
            args.add(like.clone())
                .map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }

    // `Math.min(Math.max(Number(limit) || 200, 1), 500)`
    let limit = match number_param(params.get("limit")) {
        Some(number) if number != 0.0 => number.max(1.0).min(500.0),
        _ => 200.0,
    };
    let offset = number_param(params.get("offset"))
        .map(|number| number.max(0.0))
        .unwrap_or(0.0);

    let mut sql = String::from(
        "SELECT a.id, a.actor_user_id, a.action, a.target_type, a.target_id, a.details, \
         a.created_at, u.display_name AS actor_name, u.email AS actor_email \
         FROM audit_logs a LEFT JOIN users u ON u.id = a.actor_user_id",
    );
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY a.id DESC LIMIT ? OFFSET ?");
    args.add(limit as i64)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    args.add(offset as i64)
        .map_err(|error| ApiError::internal(error.to_string()))?;

    let rows = sqlx::query_as_with::<_, AuditRow, _>(sqlx::AssertSqlSafe(sql.as_str()), args)
        .fetch_all(db)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;

    let items: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let mut item = Map::new();
            item.insert("id".to_string(), json!(row.id));
            item.insert("actor_user_id".to_string(), json!(row.actor_user_id));
            item.insert("action".to_string(), json!(row.action));
            item.insert("target_type".to_string(), json!(row.target_type));
            item.insert("target_id".to_string(), json!(row.target_id));
            item.insert(
                "details".to_string(),
                row.details.map_or(Value::Null, Value::String),
            );
            item.insert("created_at".to_string(), json!(row.created_at));
            item.insert("actor_name".to_string(), json!(row.actor_name));
            item.insert("actor_email".to_string(), json!(row.actor_email));
            Value::Object(item)
        })
        .collect();

    Ok(json!({ "items": items }))
}

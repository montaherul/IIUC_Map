use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};

use crate::{
    auth::{now_iso, CurrentUser},
    error::{ApiError, ApiResult},
    state::{AppState, ServerEvent},
    validation::{self, LIMITS, SHARE_AUDIENCES},
};

pub const STALE_AFTER_MS: i64 = 60_000;
const DEFAULT_SHARE_MS: i64 = 2 * 60 * 60 * 1000;

fn db_err(e: sqlx::Error) -> ApiError {
    ApiError::internal(e.to_string())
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

fn parse_iso_ms(value: &str) -> Option<i64> {
    let s = value.trim();
    if s.is_empty() {
        return None;
    }
    let (body, offset_secs) = if let Some(body) = s.strip_suffix('Z').or_else(|| s.strip_suffix('z')) {
        (body, 0i64)
    } else {
        let bytes = s.as_bytes();
        let mut found: Option<(&str, i64)> = None;
        for &pos in &[bytes.len().saturating_sub(6), bytes.len().saturating_sub(5)] {
            if pos >= 10 && pos < bytes.len() && (bytes[pos] == b'+' || bytes[pos] == b'-') {
                let sign = if bytes[pos] == b'-' { -1i64 } else { 1i64 };
                let tail = &s[pos + 1..];
                let mut pieces = tail.split(':');
                let hours: i64 = match pieces.next().and_then(|p| p.parse().ok()) {
                    Some(v) => v,
                    None => continue,
                };
                let minutes: i64 = pieces.next().unwrap_or("0").parse().unwrap_or(-1);
                if pieces.next().is_some() || hours > 23 || minutes < 0 || minutes > 59 {
                    return None;
                }
                found = Some((&s[..pos], sign * (hours * 3600 + minutes * 60)));
                break;
            }
        }
        match found {
            Some(v) => v,
            None => return None,
        }
    };
    let body = body.trim();
    let (date_part, time_part) = match body.find(|c| matches!(c, 'T' | 't' | ' ')) {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };
    let mut date_parts = date_part.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month_u8: u8 = date_parts.next()?.parse().ok()?;
    let day: u8 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(month_u8).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    let (hour, minute, second, fraction) = match time_part {
        None => (0u8, 0u8, 0u8, 0u16),
        Some(raw) => {
            let raw = raw.trim();
            let (clock, fraction) = match raw.split_once('.') {
                Some((clock, fraction)) => {
                    let digits: String = fraction
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .take(3)
                        .collect();
                    let ms = if digits.is_empty() {
                        0u16
                    } else {
                        format!("{digits:0<3}").parse::<u16>().ok()?
                    };
                    (clock, ms)
                }
                None => (raw, 0u16),
            };
            let mut clock_parts = clock.split(':');
            let hour: u8 = clock_parts.next()?.parse().ok()?;
            let minute: u8 = clock_parts.next()?.parse().ok()?;
            let second: u8 = clock_parts.next().unwrap_or("0").parse().ok()?;
            if clock_parts.next().is_some() {
                return None;
            }
            (hour, minute, second, fraction)
        }
    };
    let clock = time::Time::from_hms_milli(hour, minute, second, fraction).ok()?;
    let local = time::OffsetDateTime::new_utc(date, clock);
    let utc_nanos = local.unix_timestamp_nanos() - (offset_secs as i128) * 1_000_000_000;
    Some((utc_nanos / 1_000_000) as i64)
}

pub fn is_expired(expires_at: Option<&str>, now: i64) -> bool {
    expires_at
        .and_then(parse_iso_ms)
        .map(|ms| ms <= now)
        .unwrap_or(false)
}

pub fn is_stale(recorded_at: Option<&str>, now: i64) -> bool {
    match recorded_at.and_then(parse_iso_ms) {
        Some(ms) => now - ms > STALE_AFTER_MS,
        None => true,
    }
}

fn normalize_selected_user_ids(value: Option<&Value>) -> ApiResult<Option<Vec<i64>>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let arr = value
        .as_array()
        .ok_or_else(|| ApiError::validation("selectedUserIds must be an array"))?;
    let mut ids: Vec<i64> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for raw in arr {
        let id = match raw {
            Value::Number(n) => n
                .as_i64()
                .or_else(|| n.as_f64().and_then(|f| if f.fract() == 0.0 { Some(f as i64) } else { None })),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        };
        let Some(id) = id else {
            return Err(ApiError::validation("selectedUserIds contains an invalid user id"));
        };
        if id <= 0 {
            return Err(ApiError::validation("selectedUserIds contains an invalid user id"));
        }
        if seen.contains(&id) {
            continue;
        }
        seen.insert(id);
        ids.push(id);
    }
    if ids.len() as u64 > LIMITS.selectedAudienceMax {
        return Err(ApiError::validation(format!(
            "selectedUserIds exceeds the maximum of {}",
            LIMITS.selectedAudienceMax
        )));
    }
    Ok(Some(ids))
}

async fn get_selected_viewer_ids(db: &SqlitePool, user_id: i64) -> ApiResult<Vec<i64>> {
    let rows = sqlx::query(
        "SELECT viewer_id FROM location_audience_members WHERE user_id = ? ORDER BY viewer_id",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    Ok(rows.iter().map(|r| r.get::<i64, _>("viewer_id")).collect())
}

async fn replace_selected_viewer_ids(
    db: &SqlitePool,
    user_id: i64,
    viewer_ids: &[i64],
    now: &str,
) -> ApiResult<()> {
    sqlx::query("DELETE FROM location_audience_members WHERE user_id = ?")
        .bind(user_id)
        .execute(db)
        .await
        .map_err(db_err)?;
    for viewer_id in viewer_ids {
        sqlx::query(
            "INSERT OR IGNORE INTO location_audience_members(user_id, viewer_id, created_at) VALUES (?, ?, ?)",
        )
        .bind(user_id)
        .bind(viewer_id)
        .bind(now)
        .execute(db)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

async fn assert_selectable_users(db: &SqlitePool, user_id: i64, viewer_ids: &[i64]) -> ApiResult<()> {
    if viewer_ids.is_empty() {
        return Err(ApiError::validation(
            "Select at least one person for the selected audience",
        ));
    }
    let placeholders = std::iter::repeat("?")
        .take(viewer_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT id FROM users WHERE id IN ({placeholders}) AND id <> ? AND is_active = 1 AND approval_status = 'approved'"
    );
    let mut q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.as_str()));
    for id in viewer_ids {
        q = q.bind(*id);
    }
    q = q.bind(user_id);
    let rows = q.fetch_all(db).await.map_err(db_err)?;
    if rows.len() != viewer_ids.len() {
        return Err(ApiError::validation("One or more selected users are unavailable"));
    }
    Ok(())
}

pub async fn cleanup_stale(db: &SqlitePool, now: &str) -> ApiResult<()> {
    let cutoff = iso_from_ms(now_ms() - STALE_AFTER_MS);
    sqlx::query("DELETE FROM live_locations WHERE expires_at IS NOT NULL AND expires_at <= ?")
        .bind(now)
        .execute(db)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM live_locations WHERE recorded_at <= ?")
        .bind(&cutoff)
        .execute(db)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "UPDATE sharing_preferences SET is_sharing = 0, audience = 'none', expires_at = NULL, updated_at = ? \
         WHERE is_sharing = 1 AND expires_at IS NOT NULL AND expires_at <= ?",
    )
    .bind(now)
    .bind(now)
    .execute(db)
    .await
    .map_err(db_err)?;
    Ok(())
}

pub async fn sweep_stale(db: &SqlitePool) -> ApiResult<Vec<i64>> {
    let now = now_iso();
    let cutoff = iso_from_ms(now_ms() - STALE_AFTER_MS);
    let rows = sqlx::query_scalar::<_, i64>(
        "SELECT DISTINCT user_id FROM live_locations WHERE (expires_at IS NOT NULL AND expires_at <= ?) OR recorded_at <= ?",
    )
    .bind(&now)
    .bind(&cutoff)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    cleanup_stale(db, &now).await?;
    Ok(rows)
}

fn row_to_prefs(row: &sqlx::sqlite::SqliteRow, selected_user_ids: Vec<i64>) -> Value {
    let is_sharing = row.try_get::<i64, _>("is_sharing").unwrap_or(0) != 0;
    let audience: String = row.try_get("audience").unwrap_or_else(|_| "none".to_string());
    let expires_at: Option<String> = row.try_get("expires_at").ok();
    let updated_at: Option<String> = row.try_get("updated_at").ok();
    let paused = !is_sharing && audience != "none";
    json!({
        "user_id": row.try_get::<i64, _>("user_id").unwrap_or(0),
        "is_sharing": is_sharing,
        "audience": audience,
        "expires_at": expires_at,
        "updated_at": updated_at,
        "selectedUserIds": selected_user_ids,
        "paused": paused,
    })
}

pub async fn get_prefs(db: &SqlitePool, user_id: i64) -> ApiResult<Option<Value>> {
    cleanup_stale(db, &now_iso()).await?;
    let row = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let selected = get_selected_viewer_ids(db, user_id).await?;
    Ok(Some(row_to_prefs(&row, selected)))
}

pub async fn set_prefs(db: &SqlitePool, user_id: i64, body: &Value) -> ApiResult<Value> {
    let is_sharing = validation::validate_bool(
        body.get("isSharing").unwrap_or(&Value::Null),
        "isSharing",
        Some(false),
    )?
    .unwrap_or(false);
    let existing = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;

    let mut next_audience = "none".to_string();
    let mut next_expiry: Option<String> = None;
    let mut next_selected: Vec<i64> = Vec::new();

    if is_sharing {
        let requested_raw = if let Some(v) = body.get("audience") {
            if !v.is_null() {
                v.clone()
            } else {
                existing
                    .as_ref()
                    .and_then(|r| r.try_get::<String, _>("audience").ok())
                    .map(Value::String)
                    .unwrap_or(Value::Null)
            }
        } else {
            existing
                .as_ref()
                .and_then(|r| r.try_get::<String, _>("audience").ok())
                .map(Value::String)
                .unwrap_or(Value::Null)
        };
        let requested = validation::validate_audience(&requested_raw, true, false)?;
        let requested = requested.unwrap_or_else(|| "none".to_string());
        if requested == "none" || !SHARE_AUDIENCES.contains(&requested.as_str()) {
            return Err(ApiError::new(
                axum::http::StatusCode::BAD_REQUEST,
                "VALIDATION",
                "Select a valid sharing audience",
            ));
        }
        next_audience = requested.clone();

        let existing_expiry = existing
            .as_ref()
            .and_then(|r| r.try_get::<Option<String>, _>("expires_at").ok().flatten())
            .filter(|e| !is_expired(Some(e.as_str()), now_ms()));

        let expires_at_val = body.get("expiresAt").cloned().unwrap_or(Value::Null);
        let duration_val = body.get("durationMinutes").cloned().unwrap_or(Value::Null);
        let parsed_expiry =
            validation::parse_future_expiry(&expires_at_val, &duration_val, false, LIMITS.expiryMaxDays)?;
        next_expiry = parsed_expiry
            .or(existing_expiry)
            .or_else(|| Some(iso_from_ms(now_ms() + DEFAULT_SHARE_MS)));

        if requested == "selected" {
            let requested_ids = if body.get("selectedUserIds").is_some() {
                normalize_selected_user_ids(body.get("selectedUserIds"))?
            } else {
                Some(get_selected_viewer_ids(db, user_id).await?)
            };
            next_selected = requested_ids.unwrap_or_default();
            assert_selectable_users(db, user_id, &next_selected).await?;
        }
    }

    let now = now_iso();
    sqlx::query(
        "INSERT INTO sharing_preferences(user_id, is_sharing, audience, expires_at, updated_at) \
         VALUES (?, ?, ?, ?, ?) ON CONFLICT(user_id) DO UPDATE SET \
         is_sharing=excluded.is_sharing, audience=excluded.audience, expires_at=excluded.expires_at, updated_at=excluded.updated_at",
    )
    .bind(user_id)
    .bind(if is_sharing { 1i64 } else { 0i64 })
    .bind(&next_audience)
    .bind(&next_expiry)
    .bind(&now)
    .execute(db)
    .await
    .map_err(db_err)?;

    if is_sharing && next_audience == "selected" {
        replace_selected_viewer_ids(db, user_id, &next_selected, &now).await?;
    } else {
        // Keeping stale recipient lists would be a privacy surprise if the user later switches back to "selected".
        replace_selected_viewer_ids(db, user_id, &[], &now).await?;
    }

    if !is_sharing {
        sqlx::query("DELETE FROM live_locations WHERE user_id = ?")
            .bind(user_id)
            .execute(db)
            .await
            .map_err(db_err)?;
    }

    let prefs = get_prefs(db, user_id).await?;
    prefs.ok_or_else(|| ApiError::internal("Failed to load sharing preferences"))
}

pub async fn pause(db: &SqlitePool, user_id: i64) -> ApiResult<Value> {
    let existing = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let Some(existing) = existing else {
        let prefs = get_prefs(db, user_id).await?;
        return prefs.ok_or_else(|| ApiError::internal("Preferences not found"));
    };
    let audience: String = existing
        .try_get("audience")
        .unwrap_or_else(|_| "none".to_string());
    if audience == "none" {
        return set_prefs(db, user_id, &json!({"isSharing": false, "audience": "none"})).await;
    }
    let now = now_iso();
    sqlx::query("UPDATE sharing_preferences SET is_sharing = 0, updated_at = ? WHERE user_id = ?")
        .bind(&now)
        .bind(user_id)
        .execute(db)
        .await
        .map_err(db_err)?;
    sqlx::query("DELETE FROM live_locations WHERE user_id = ?")
        .bind(user_id)
        .execute(db)
        .await
        .map_err(db_err)?;
    let prefs = get_prefs(db, user_id).await?;
    prefs.ok_or_else(|| ApiError::internal("Failed to load sharing preferences"))
}

pub async fn resume(db: &SqlitePool, user_id: i64, payload: &Value) -> ApiResult<Value> {
    let existing = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let existing_audience = existing
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("audience").ok())
        .filter(|a| a != "none");
    let audience = payload
        .get("audience")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or(existing_audience)
        .unwrap_or_else(|| "all_authenticated".to_string());
    let existing_expiry = existing
        .as_ref()
        .and_then(|r| r.try_get::<Option<String>, _>("expires_at").ok().flatten())
        .filter(|e| !is_expired(Some(e.as_str()), now_ms()));

    let mut body = match payload {
        Value::Object(map) => Value::Object(map.clone()),
        _ => json!({}),
    };
    if let Value::Object(map) = &mut body {
        map.insert("isSharing".to_string(), Value::Bool(true));
        map.insert("audience".to_string(), Value::String(audience));
        let has_expires = map.get("expiresAt").map(|v| !v.is_null()).unwrap_or(false);
        let has_duration = map
            .get("durationMinutes")
            .map(|v| !v.is_null())
            .unwrap_or(false);
        if let Some(exp) = existing_expiry {
            if !has_expires && !has_duration {
                map.insert("expiresAt".to_string(), Value::String(exp));
            }
        }
    }
    set_prefs(db, user_id, &body).await
}

pub async fn upsert_live(
    db: &SqlitePool,
    user_id: i64,
    latitude: f64,
    longitude: f64,
    accuracy: Option<f64>,
) -> ApiResult<Value> {
    let prefs_row = sqlx::query("SELECT * FROM sharing_preferences WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let Some(prefs_row) = prefs_row else {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "NOT_SHARING",
            "Sharing not enabled",
        ));
    };
    let is_sharing = prefs_row.try_get::<i64, _>("is_sharing").unwrap_or(0) != 0;
    let audience: String = prefs_row
        .try_get("audience")
        .unwrap_or_else(|_| "none".to_string());
    let expires_at: Option<String> = prefs_row.try_get("expires_at").ok().flatten();
    if !is_sharing {
        let paused = audience != "none";
        return Err(if paused {
            ApiError::new(axum::http::StatusCode::FORBIDDEN, "PAUSED", "Sharing is paused")
        } else {
            ApiError::new(
                axum::http::StatusCode::FORBIDDEN,
                "NOT_SHARING",
                "Sharing not enabled",
            )
        });
    }
    if is_expired(expires_at.as_deref(), now_ms()) {
        // clear prefs (same as node setPrefs false/none)
        let _ = set_prefs(
            db,
            user_id,
            &json!({"isSharing": false, "audience": "none", "expiresAt": null}),
        )
        .await;
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "EXPIRED",
            "Sharing expired",
        ));
    }

    let now = now_iso();
    sqlx::query(
        "INSERT INTO live_locations(user_id, latitude, longitude, accuracy, recorded_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(user_id) DO UPDATE SET \
         latitude=excluded.latitude, longitude=excluded.longitude, accuracy=excluded.accuracy, \
         recorded_at=excluded.recorded_at, expires_at=excluded.expires_at",
    )
    .bind(user_id)
    .bind(latitude)
    .bind(longitude)
    .bind(accuracy)
    .bind(&now)
    .bind(&expires_at)
    .execute(db)
    .await
    .map_err(db_err)?;

    let row = sqlx::query("SELECT * FROM live_locations WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let Some(row) = row else {
        return Err(ApiError::internal("Failed to load live location"));
    };
    Ok(row_to_location(&row))
}

pub async fn stop(db: &SqlitePool, user_id: i64) -> ApiResult<Value> {
    set_prefs(
        db,
        user_id,
        &json!({"isSharing": false, "audience": "none", "expiresAt": null}),
    )
    .await
}

fn row_to_location(row: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "user_id": row.try_get::<i64, _>("user_id").unwrap_or(0),
        "latitude": row.try_get::<f64, _>("latitude").ok(),
        "longitude": row.try_get::<f64, _>("longitude").ok(),
        "accuracy": row.try_get::<Option<f64>, _>("accuracy").ok().flatten(),
        "recorded_at": row.try_get::<Option<String>, _>("recorded_at").ok().flatten(),
        "expires_at": row.try_get::<Option<String>, _>("expires_at").ok().flatten(),
    })
}

pub fn can_view(
    viewer: &CurrentUser,
    _sharer_role: &str,
    audience: &str,
    selected_viewer_ids: &[i64],
) -> bool {
    match audience {
        "all_authenticated" | "campus" | "students" => {
            matches!(viewer.role.as_str(), "student" | "teacher" | "admin")
        }
        "teachers" => matches!(viewer.role.as_str(), "teacher" | "admin"),
        "selected" => selected_viewer_ids.iter().any(|id| *id == viewer.id),
        _ => false,
    }
}

async fn selected_membership_map(db: &SqlitePool) -> ApiResult<HashMap<i64, Vec<i64>>> {
    let rows = sqlx::query("SELECT user_id, viewer_id FROM location_audience_members")
        .fetch_all(db)
        .await
        .map_err(db_err)?;
    let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in rows {
        let user_id: i64 = row.get("user_id");
        let viewer_id: i64 = row.get("viewer_id");
        map.entry(user_id).or_default().push(viewer_id);
    }
    Ok(map)
}

pub async fn list_visible(db: &SqlitePool, viewer: &CurrentUser) -> ApiResult<Vec<Value>> {
    cleanup_stale(db, &now_iso()).await?;
    let rows = sqlx::query(
        "SELECT l.*, u.display_name, r.name AS role, p.audience, p.expires_at AS pref_expires_at \
         FROM live_locations l \
         JOIN users u ON u.id = l.user_id \
         JOIN roles r ON r.id = u.role_id \
         JOIN sharing_preferences p ON p.user_id = l.user_id \
         WHERE p.is_sharing = 1 AND u.is_active = 1 AND u.approval_status = 'approved'",
    )
    .fetch_all(db)
    .await
    .map_err(db_err)?;

    let selected = selected_membership_map(db).await?;
    let now = now_ms();
    let mut items = Vec::new();
    for r in rows {
        let pref_expires: Option<String> = r.try_get("pref_expires_at").ok().flatten();
        let loc_expires: Option<String> = r.try_get("expires_at").ok().flatten();
        let exp = pref_expires.clone().or(loc_expires.clone());
        let recorded_at: Option<String> = r.try_get("recorded_at").ok().flatten();
        let role: String = r.try_get("role").unwrap_or_default();
        let audience: String = r.try_get("audience").unwrap_or_default();
        let user_id: i64 = r.try_get("user_id").unwrap_or(0);
        let selected_ids = selected.get(&user_id).cloned().unwrap_or_default();
        if is_expired(exp.as_deref(), now)
            || is_stale(recorded_at.as_deref(), now)
            || !can_view(viewer, &role, &audience, &selected_ids)
        {
            continue;
        }
        items.push(json!({
            "userId": user_id,
            "displayName": r.try_get::<Option<String>, _>("display_name").ok().flatten(),
            "role": role,
            "audience": audience,
            "latitude": r.try_get::<f64, _>("latitude").ok(),
            "longitude": r.try_get::<f64, _>("longitude").ok(),
            "accuracy": r.try_get::<Option<f64>, _>("accuracy").ok().flatten(),
            "recordedAt": recorded_at,
            "expiresAt": pref_expires.or(loc_expires),
        }));
    }
    Ok(items)
}

pub async fn get_status(db: &SqlitePool, user_id: i64) -> ApiResult<Value> {
    let prefs = get_prefs(db, user_id).await?;
    let location = sqlx::query("SELECT * FROM live_locations WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(db_err)?;
    let location = location.map(|row| row_to_location(&row)).filter(|loc| {
        let recorded_at = loc.get("recorded_at").and_then(|v| v.as_str());
        !is_stale(recorded_at, now_ms())
    });
    Ok(json!({
        "prefs": prefs,
        "location": location,
        "staleAfterMs": STALE_AFTER_MS,
    }))
}

pub async fn list_audience_candidates(db: &SqlitePool, user_id: i64) -> ApiResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT u.id, u.display_name, u.email, r.name AS role \
         FROM users u JOIN roles r ON r.id = u.role_id \
         WHERE u.is_active = 1 AND u.approval_status = 'approved' AND u.id <> ? \
         ORDER BY u.display_name, u.email",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.try_get::<i64, _>("id").ok(),
                "display_name": r.try_get::<Option<String>, _>("display_name").ok().flatten(),
                "email": r.try_get::<Option<String>, _>("email").ok().flatten(),
                "role": r.try_get::<Option<String>, _>("role").ok().flatten(),
            })
        })
        .collect())
}

pub fn emit_location_removed(state: &AppState, user_id: i64, reason: Option<&str>) {
    state.emit(ServerEvent::LocationRemoved {
        user_id,
        reason: reason.map(|s| s.to_string()),
    });
}

pub fn emit_location_updated(state: &AppState, user: &CurrentUser, loc: &Value, prefs: &Value) {
    let audience = prefs
        .get("audience")
        .and_then(|v| v.as_str())
        .unwrap_or("none")
        .to_string();
    if !prefs
        .get("is_sharing")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return;
    }
    if audience.is_empty() || audience == "none" {
        return;
    }
    let lat = loc.get("latitude").cloned().unwrap_or(Value::Null);
    let lng = loc.get("longitude").cloned().unwrap_or(Value::Null);
    let acc = loc.get("accuracy").cloned().unwrap_or(Value::Null);
    let recorded_at = loc
        .get("recorded_at")
        .cloned()
        .or_else(|| loc.get("recordedAt").cloned())
        .unwrap_or(Value::Null);
    let expires_at = prefs
        .get("expires_at")
        .cloned()
        .or_else(|| prefs.get("expiresAt").cloned())
        .unwrap_or(Value::Null);
    let viewer_ids = prefs
        .get("selectedUserIds")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect::<Vec<i64>>())
        .unwrap_or_default();
    let payload = json!({
        "userId": user.id,
        "displayName": user.display_name,
        "role": user.role,
        "audience": audience,
        "latitude": lat,
        "longitude": lng,
        "accuracy": acc,
        "recordedAt": recorded_at,
        "expiresAt": expires_at,
    });
    state.emit(ServerEvent::LocationUpdated {
        payload,
        audience,
        viewer_ids,
    });
}

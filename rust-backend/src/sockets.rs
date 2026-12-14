use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::header;
use serde_json::{json, Value};
use socketioxide::extract::{AckSender, Data, SocketRef, State};
use socketioxide::layer::SocketIoLayer;
use socketioxide::SocketIo;
use tracing::error;

use crate::auth::{self, CurrentUser};
use crate::services;
use crate::state::{AppState, ServerEvent};
use crate::validation;

const UPDATE_THROTTLE_MS: u128 = 1000;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn cookie_value(raw: &str, name: &str) -> Option<String> {
    for pair in raw.split(';') {
        if let Some((key, value)) = pair.trim().split_once('=') {
            if key == name {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn user_room(user_id: i64) -> String {
    format!("user:{user_id}")
}

fn audience_room(audience: &str) -> String {
    format!("aud:{audience}")
}

fn marker_room(marker_id: i64) -> String {
    format!("marker:{marker_id}")
}

fn can_join_audience(user: &CurrentUser, audience: &str) -> bool {
    match audience {
        "all_authenticated" | "campus" => true,
        "students" => matches!(user.role.as_str(), "student" | "teacher" | "admin"),
        "teachers" => matches!(user.role.as_str(), "teacher" | "admin"),
        _ => false,
    }
}

async fn fresh_active_user(state: &Arc<AppState>, user_id: i64) -> Option<CurrentUser> {
    let row = sqlx::query(
        "SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status, r.name AS role \
         FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = ?",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .ok()??;

    let is_active: i64 = sqlx::Row::try_get(&row, "is_active").ok()?;
    let approval: Option<String> = sqlx::Row::try_get(&row, "approval_status").ok()?;
    let approval = approval.unwrap_or_else(|| "approved".to_string());
    if is_active == 0 || approval != "approved" {
        return None;
    }
    Some(CurrentUser {
        id: sqlx::Row::try_get(&row, "id").ok()?,
        email: sqlx::Row::try_get(&row, "email").ok()?,
        display_name: sqlx::Row::try_get(&row, "display_name").ok()?,
        role: sqlx::Row::try_get(&row, "role").ok()?,
        is_active: true,
        approval_status: approval,
    })
}

fn emit_location_removed(io: &SocketIo, user_id: i64, reason: &str) {
    let payload = json!({ "userId": user_id, "reason": reason });
    let io = io.clone();
    tokio::spawn(async move {
        let _ = io.emit("location:removed", &payload).await;
    });
}

async fn emit_location_update_direct(
    io: &SocketIo,
    user: &CurrentUser,
    loc: &Value,
    prefs: &Value,
) {
    let is_sharing = prefs.get("is_sharing").and_then(|v| v.as_bool()).unwrap_or(false);
    let audience = prefs
        .get("audience")
        .and_then(|v| v.as_str())
        .unwrap_or("none");
    if !is_sharing || audience.is_empty() || audience == "none" {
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
    let event = json!({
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

    if audience == "selected" {
        let viewer_ids = prefs
            .get("selectedUserIds")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect::<Vec<i64>>())
            .unwrap_or_default();
        for viewer_id in viewer_ids {
            let _ = io.to(user_room(viewer_id)).emit("location:updated", &event).await;
        }
        return;
    }

    let _ = io.to(audience_room(audience)).emit("location:updated", &event).await;
}

pub fn build_layer(state: Arc<AppState>) -> (SocketIoLayer, SocketIo) {
    SocketIo::builder().with_state(state).build_layer()
}

pub fn register_handlers(io: &SocketIo, state: Arc<AppState>) {
    let _ = state;
    io.ns("/", on_connect);
}

async fn on_connect(socket: SocketRef, State(state): State<Arc<AppState>>) {
    // Authenticate handshake using session cookie.
    let cookie_header = socket
        .req_parts()
        .headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let token = cookie_value(cookie_header, &state.config.session_cookie_name);
    let Some(token) = token else {
        let _ = socket.disconnect();
        return;
    };

    // Manual session lookup (uses same logic as auth::user_from_cookie).
    let user = auth::user_from_cookie(&state, cookie_header).await;
    let Some(user) = user else {
        let _ = socket.disconnect();
        return;
    };

    // Re-check DB user is active and approved (NULL treated as approved).
    let fresh = fresh_active_user(&state, user.id).await;
    let Some(fresh_user) = fresh else {
        // Best-effort global removal + disconnect.
        let io = state.io.get().expect("socket io").clone();
        emit_location_removed(&io, user.id, "account_inactive");
        let _ = socket.disconnect();
        return;
    };

    // Store user in socket extensions for handlers.
    socket.extensions.insert(fresh_user.clone());

    // Join rooms.
    let _ = socket.join(audience_room("all_authenticated"));
    let _ = socket.join(audience_room("campus"));
    let _ = socket.join(user_room(fresh_user.id));
    if can_join_audience(&fresh_user, "students") {
        let _ = socket.join(audience_room("students"));
    }
    if can_join_audience(&fresh_user, "teachers") {
        let _ = socket.join(audience_room("teachers"));
    }
    if fresh_user.role == "admin" {
        let _ = socket.join("admin");
    }

    // Emit snapshot to the connecting socket.
    let snapshot_user = fresh_user.clone();
    let snapshot_state = state.clone();
    let socket_for_snapshot = socket.clone();
    tokio::spawn(async move {
        match services::locations::list_visible(&snapshot_state.db, &snapshot_user).await {
            Ok(items) => {
                let _ = socket_for_snapshot.emit("location:snapshot", &items);
            }
            Err(e) => {
                error!("snapshot emit failed: {}", e.message);
            }
        }
    });

    // Per-socket throttle state.
    let last_update_ms: Arc<std::sync::Mutex<u128>> = Arc::new(std::sync::Mutex::new(0));

    // Register event handlers.
    register_socket_handlers(socket.clone(), state.clone(), fresh_user, last_update_ms);

    // suppress unused token warning
    let _ = token;
}

fn register_socket_handlers(
    socket: SocketRef,
    state: Arc<AppState>,
    user: CurrentUser,
    last_update_ms: Arc<std::sync::Mutex<u128>>,
) {
    // snapshot:request
    {
        let socket = socket.clone();
        let state = state.clone();
        let user = user.clone();
        socket.on("snapshot:request", move |ack: AckSender| {
            let socket = socket.clone();
            let state = state.clone();
            let user = user.clone();
            async move {
                match services::locations::list_visible(&state.db, &user).await {
                    Ok(items) => {
                        let _ = ack.send(&json!({"ok": true, "items": items}));
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message}));
                    }
                }
                let _ = socket;
            }
        });
    }

    // location:status
    {
        let state = state.clone();
        let user = user.clone();
        socket.on("location:status", move |ack: AckSender| {
            let state = state.clone();
            let user = user.clone();
            async move {
                let prefs = services::locations::get_prefs(&state.db, user.id).await.ok().flatten();
                let live = sqlx::query("SELECT * FROM live_locations WHERE user_id = ?")
                    .bind(user.id)
                    .fetch_optional(&state.db)
                    .await
                    .ok()
                    .flatten();

                let now = now_ms() as i64;
                let (is_sharing, audience, selected_user_ids) = if let Some(p) = prefs.as_ref() {
                    (
                        p.get("is_sharing").and_then(|v| v.as_bool()).unwrap_or(false),
                        p.get("audience").and_then(|v| v.as_str()).unwrap_or("none").to_string(),
                        p.get("selectedUserIds").cloned().unwrap_or_else(|| json!([])),
                    )
                } else {
                    (false, "none".to_string(), json!([]))
                };

                let live_expires = live.as_ref().and_then(|r| sqlx::Row::try_get::<Option<String>, _>(r, "expires_at").ok().flatten());
                let live_not_expired = live_expires
                    .as_deref()
                    .and_then(|s| {
                        // parse ISO to ms
                        parse_iso_ms(s)
                    })
                    .map(|ms| ms > now)
                    .unwrap_or(true);
                let sharing = is_sharing && live.is_some() && live_not_expired;
                let paused = !is_sharing && audience != "none";

                let location = live.as_ref().map(|row| {
                    json!({
                        "latitude": sqlx::Row::try_get::<f64, _>(row, "latitude").ok(),
                        "longitude": sqlx::Row::try_get::<f64, _>(row, "longitude").ok(),
                        "accuracy": sqlx::Row::try_get::<Option<f64>, _>(row, "accuracy").ok().flatten(),
                        "recordedAt": sqlx::Row::try_get::<Option<String>, _>(row, "recorded_at").ok().flatten(),
                        "expiresAt": sqlx::Row::try_get::<Option<String>, _>(row, "expires_at").ok().flatten(),
                    })
                });

                let _ = ack.send(&json!({
                    "ok": true,
                    "sharing": sharing,
                    "paused": paused,
                    "audience": audience,
                    "selectedUserIds": selected_user_ids,
                    "location": location,
                }));
            }
        });
    }

    // location:update
    {
        let state = state.clone();
        let user = user.clone();
        let socket = socket.clone();
        let last_update_ms = last_update_ms.clone();
        socket.on("location:update", move |Data::<Value>(data), ack: AckSender| {
            let state = state.clone();
            let user = user.clone();
            let io = state.io.get().expect("socket io").clone();
            let last_update_ms = last_update_ms.clone();
            async move {
                let lat = match validation::validate_latitude(data.get("latitude").unwrap_or(&Value::Null), true) {
                    Ok(Some(v)) => v,
                    Ok(None) => {
                        let _ = ack.send(&json!({"ok": false, "error": "latitude is required", "code": "VALIDATION"}));
                        return;
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message, "code": e.code}));
                        return;
                    }
                };
                let lng = match validation::validate_longitude(data.get("longitude").unwrap_or(&Value::Null), true) {
                    Ok(Some(v)) => v,
                    Ok(None) => {
                        let _ = ack.send(&json!({"ok": false, "error": "longitude is required", "code": "VALIDATION"}));
                        return;
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message, "code": e.code}));
                        return;
                    }
                };
                let accuracy = match validation::validate_accuracy(data.get("accuracy").unwrap_or(&Value::Null)) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message, "code": e.code}));
                        return;
                    }
                };

                let now = now_ms();
                let last = last_update_ms.lock().ok().map(|v| *v).unwrap_or(0);
                if now.saturating_sub(last) < UPDATE_THROTTLE_MS {
                    let _ = ack.send(&json!({"ok": true, "throttled": true}));
                    return;
                }

                match services::locations::upsert_live(&state.db, user.id, lat, lng, accuracy).await {
                    Ok(loc) => {
                        if let Ok(mut guard) = last_update_ms.lock() {
                            *guard = now;
                        }
                        let prefs = services::locations::get_prefs(&state.db, user.id)
                            .await
                            .ok()
                            .flatten()
                            .unwrap_or(Value::Null);
                        emit_location_update_direct(&io, &user, &loc, &prefs).await;
                        let _ = ack.send(&json!({"ok": true}));
                    }
                    Err(e) => {
                        if e.code == "EXPIRED" || e.code == "NOT_SHARING" || e.code == "PAUSED" {
                            let reason = e.code.to_lowercase();
                            emit_location_removed(&io, user.id, &reason);
                        }
                        let _ = ack.send(&json!({"ok": false, "error": e.message, "code": e.code}));
                    }
                }
            }
        });
    }

    // location:pause
    {
        let state = state.clone();
        let user = user.clone();
        let socket = socket.clone();
        socket.on("location:pause", move |ack: AckSender| {
            let state = state.clone();
            let user = user.clone();
            let io = state.io.get().expect("socket io").clone();
            async move {
                match services::locations::pause(&state.db, user.id).await {
                    Ok(prefs) => {
                        emit_location_removed(&io, user.id, "paused");
                        let _ = ack.send(&json!({"ok": true, "prefs": prefs}));
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message}));
                    }
                }
            }
        });
    }

    // location:resume
    {
        let state = state.clone();
        let user = user.clone();
        socket.on("location:resume", move |Data::<Value>(data), ack: AckSender| {
            let state = state.clone();
            let user = user.clone();
            async move {
                let payload = if data.is_null() { json!({}) } else { data };
                match services::locations::resume(&state.db, user.id, &payload).await {
                    Ok(prefs) => {
                        let _ = ack.send(&json!({"ok": true, "prefs": prefs}));
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message, "code": e.code}));
                    }
                }
            }
        });
    }

    // location:stop
    {
        let state = state.clone();
        let user = user.clone();
        let last_update_ms = last_update_ms.clone();
        let socket = socket.clone();
        socket.on("location:stop", move |ack: AckSender| {
            let state = state.clone();
            let user = user.clone();
            let io = state.io.get().expect("socket io").clone();
            let last_update_ms = last_update_ms.clone();
            async move {
                match services::locations::stop(&state.db, user.id).await {
                    Ok(_) => {
                        if let Ok(mut guard) = last_update_ms.lock() {
                            *guard = 0;
                        }
                        emit_location_removed(&io, user.id, "stopped");
                        let _ = ack.send(&json!({"ok": true}));
                    }
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message}));
                    }
                }
            }
        });
    }

    // marker:join
    {
        let state = state.clone();
        let socket = socket.clone();
        socket.on("marker:join", move |Data::<Value>(data), ack: AckSender| {
            let state = state.clone();
            let socket = socket.clone();
            async move {
                let marker_id_val = data.get("markerId").cloned().unwrap_or(Value::Null);
                let id = match validation::validate_id(&marker_id_val, "markerId") {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message}));
                        return;
                    }
                };
                let exists = sqlx::query_scalar::<_, i64>(
                    "SELECT id FROM markers WHERE id = ? AND is_active = 1",
                )
                .bind(id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten();
                if exists.is_none() {
                    let _ = ack.send(&json!({"ok": false, "error": "Marker not found"}));
                    return;
                }
                let _ = socket.join(marker_room(id));
                let _ = ack.send(&json!({"ok": true}));
            }
        });
    }

    // marker:leave
    {
        let socket = socket.clone();
        socket.on("marker:leave", move |Data::<Value>(data), ack: AckSender| {
            let socket = socket.clone();
            async move {
                let marker_id_val = data.get("markerId").cloned().unwrap_or(Value::Null);
                let id = match validation::validate_id(&marker_id_val, "markerId") {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = ack.send(&json!({"ok": false, "error": e.message}));
                        return;
                    }
                };
                let _ = socket.leave(marker_room(id));
                let _ = ack.send(&json!({"ok": true}));
            }
        });
    }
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
    let (hour, minute, second, ms) = match time_part {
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
            (hour, minute, second, ms)
        }
    };
    let clock = time::Time::from_hms_milli(hour, minute, second, ms).ok()?;
    let local = time::OffsetDateTime::new_utc(date, clock);
    let utc_nanos = local.unix_timestamp_nanos() - (offset_secs as i128) * 1_000_000_000;
    Some((utc_nanos / 1_000_000) as i64)
}

pub fn spawn_event_bridge(io: SocketIo, mut rx: tokio::sync::broadcast::Receiver<ServerEvent>) {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(event) => match event {
                    ServerEvent::LocationRemoved { user_id, reason } => {
                        let payload = json!({ "userId": user_id, "reason": reason });
                        let _ = io.emit("location:removed", &payload).await;
                    }
                    ServerEvent::LocationUpdated {
                        payload,
                        audience,
                        viewer_ids,
                    } => {
                        if audience == "selected" {
                            for viewer_id in viewer_ids {
                                let _ = io
                                    .to(user_room(viewer_id))
                                    .emit("location:updated", &payload)
                                    .await;
                            }
                        } else if !audience.is_empty() && audience != "none" {
                            let _ = io
                                .to(audience_room(&audience))
                                .emit("location:updated", &payload)
                                .await;
                        }
                    }
                    ServerEvent::MarkerCreated(marker) => {
                        let _ = io.emit("marker:created", &marker).await;
                    }
                    ServerEvent::MarkerUpdated(marker) => {
                        let _ = io.emit("marker:updated", &marker).await;
                    }
                    ServerEvent::MarkerDeleted(id) => {
                        let _ = io.emit("marker:deleted", &json!({ "id": id })).await;
                    }
                },
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    error!("socket event bridge lagged by {n} messages");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

pub async fn run_sweep(state: Arc<AppState>, io: SocketIo) {
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(state.config.stale_sweep_ms));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        match services::locations::sweep_stale(&state.db).await {
            Ok(user_ids) => {
                for user_id in user_ids {
                    let payload = json!({ "userId": user_id, "reason": "stale" });
                    let _ = io.emit("location:removed", &payload).await;
                }
            }
            Err(e) => {
                error!("[stale-sweep] {}", e.message);
            }
        }
    }
}


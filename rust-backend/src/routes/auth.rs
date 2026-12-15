use std::sync::Arc;

use axum::{
    extract::State,
    http::{header, Extensions, HeaderMap},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    auth::{
        self, build_cookie, create_session, destroy_other_sessions, destroy_session,
        find_user_by_email, get_session_user, hash_password, insert_sharing_preferences,
        insert_user, now_iso, role_id_by_name, update_user_password_hash, verify_password,
    },
    error::{ok, ApiError, ApiResult},
    state::AppState,
    validation::{self, LIMITS},
};

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/change-password", post(change_password))
        .route("/me", get(me))
        .with_state(state)
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        if let Some((key, value)) = pair.trim().split_once('=') {
            if key == name {
                return Some(value.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn clear_cookie_header(state: &AppState) -> (axum::http::HeaderName, String) {
    (header::SET_COOKIE, build_cookie(&state.config, "", true))
}

fn set_cookie_header(state: &AppState, token: &str) -> (axum::http::HeaderName, String) {
    (header::SET_COOKIE, build_cookie(&state.config, token, false))
}

async fn register(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    if !state.config.registration_enabled {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "REG_DISABLED",
            "Registration disabled",
        ));
    }

    if let (Some(password), Some(confirm_password)) = (
        body.get("password").and_then(|v| v.as_str()),
        body.get("confirmPassword").and_then(|v| v.as_str()),
    ) {
        if password != confirm_password {
            return Err(ApiError::validation("Passwords do not match"));
        }
    }

    let terms_accepted =
        validation::validate_bool(body.get("termsAccepted").unwrap_or(&Value::Null), "termsAccepted", Some(false))?
            .unwrap_or(false);
    if !terms_accepted {
        return Err(ApiError::validation("Terms consent is required"));
    }

    let role_raw = body
        .get("role")
        .and_then(|v| v.as_str())
        .unwrap_or("student")
        .to_lowercase();
    if role_raw != "student" && role_raw != "teacher" {
        return Err(ApiError::validation("Role request must be student or teacher"));
    }

    let email = validation::normalize_email(body.get("email").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("email is required"))?;
    let password = validation::validate_password(body.get("password").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("password is required"))?;
    let display_name = validation::as_string(
        body.get("displayName").unwrap_or(&Value::Null),
        "displayName",
        true,
        Some(LIMITS.displayName),
    )?
    .ok_or_else(|| ApiError::validation("displayName is required"))?;

    // studentId is accepted but not stored (matches Node behavior).
    let _ = body.get("studentId");

    if find_user_by_email(&state.db, &email).await?.is_some() {
        return Err(ApiError::conflict("Registration could not be completed"));
    }

    let role_id = role_id_by_name(&state.db, &role_raw)
        .await?
        .ok_or_else(|| ApiError::validation("Role unavailable"))?;

    let hash = hash_password(&password).await?;
    let now = now_iso();
    let user_id = insert_user(&state.db, &email, &hash, &display_name, role_id, &now).await?;
    insert_sharing_preferences(&state.db, user_id, &now).await?;

    let user = get_session_user(&state.db, user_id)
        .await?
        .ok_or_else(|| ApiError::internal("Failed to load newly created user"))?;

    Ok(ok(json!({
        "user": user.safe(),
        "pending": true
    })))
}

async fn login(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> ApiResult<impl axum::response::IntoResponse> {
    let email = validation::normalize_email(body.get("email").unwrap_or(&Value::Null), true)?
        .ok_or_else(|| ApiError::validation("email is required"))?;
    let pwd = match body.get("password") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };

    let user = find_user_by_email(&state.db, &email).await?;
    let Some(user) = user else {
        return Err(ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "INVALID_CREDENTIALS",
            "Invalid credentials",
        ));
    };

    let ok_pw = verify_password(&pwd, &user.password_hash).await?;
    if !ok_pw {
        return Err(ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "INVALID_CREDENTIALS",
            "Invalid credentials",
        ));
    }

    let approval = user.approval_status.as_str();
    if approval == "pending" {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "REGISTRATION_PENDING",
            "Your account is awaiting administrator approval",
        ));
    }
    if approval == "rejected" {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "REGISTRATION_REJECTED",
            "Your registration request was declined",
        ));
    }
    if !user.is_active {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "ACCOUNT_DISABLED",
            "This account is disabled",
        ));
    }

    let token = create_session(&state, user.id).await?;
    let (cookie_name, cookie_val) = set_cookie_header(&state, &token);
    let body = ok(json!({ "user": user.safe() }));
    Ok(([(cookie_name, cookie_val)], body))
}

async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ext: Extensions,
) -> ApiResult<impl axum::response::IntoResponse> {
    let _user = auth::require_auth(&ext)?;
    if let Some(token) = cookie_value(&headers, &state.config.session_cookie_name) {
        // Best effort: destroy the session row if it exists.
        let _ = destroy_session(&state, &token).await;
    }
    let (cookie_name, cookie_val) = clear_cookie_header(&state);
    Ok(([(cookie_name, cookie_val)], ok(json!({ "loggedOut": true }))))
}

async fn change_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ext: Extensions,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let user = auth::require_auth(&ext)?;

    let current_password = match body.get("currentPassword") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::String(_)) => return Err(ApiError::validation("currentPassword is required")),
        Some(_) => return Err(ApiError::validation("currentPassword must be a string")),
        None => return Err(ApiError::validation("currentPassword is required")),
    };
    let new_password =
        validation::validate_password(body.get("newPassword").unwrap_or(&Value::Null), true)?
            .ok_or_else(|| ApiError::validation("password is required"))?;

    let record = get_session_user(&state.db, user.id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;

    let matches = verify_password(&current_password, &record.password_hash).await?;
    if !matches {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "INVALID_CURRENT_PASSWORD",
            "Current password is incorrect",
        ));
    }

    let hash = hash_password(&new_password).await?;
    update_user_password_hash(&state.db, user.id, &hash, &now_iso()).await?;

    let current_token = cookie_value(&headers, &state.config.session_cookie_name);
    destroy_other_sessions(
        &state,
        user.id,
        current_token.as_deref(),
    )
    .await?;

    Ok(ok(json!({ "changed": true })))
}

async fn me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ext: Extensions,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;

    let user = auth::require_auth(&ext)?;
    let fresh = get_session_user(&state.db, user.id).await?;
    let is_valid = fresh
        .as_ref()
        .map(|u| u.is_active && u.approval_status == "approved")
        .unwrap_or(false);
    if !is_valid {
        if let Some(token) = cookie_value(&headers, &state.config.session_cookie_name) {
            let _ = destroy_session(&state, &token).await;
        }
        let (cookie_name, cookie_val) = clear_cookie_header(&state);
        let err = ApiError::unauthorized_session();
        let mut resp = err.into_response();
        if let Ok(v) = axum::http::HeaderValue::from_str(&cookie_val) {
            resp.headers_mut().insert(cookie_name, v);
        }
        return Ok(resp);
    }

    let fresh = fresh.expect("checked above");
    Ok(ok(json!({ "user": fresh.safe() })).into_response())
}

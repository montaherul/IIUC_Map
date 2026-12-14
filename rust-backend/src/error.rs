//! Uniform API response envelope, matching `src/utils/http.js` in the Node backend.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "VALIDATION", message)
    }
    pub fn validation_details(message: impl Into<String>, max: u64) -> Self {
        Self::validation(message).with_details(json!({ "max": max }))
    }
    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "Authentication required",
        )
    }
    pub fn unauthorized_session() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "Session is no longer active",
        )
    }
    pub fn forbidden() -> Self {
        Self::new(StatusCode::FORBIDDEN, "FORBIDDEN", "Insufficient role")
    }
    pub fn forbidden_message(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "FORBIDDEN", message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "CONFLICT", message)
    }
    pub fn csrf() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "CSRF",
            "Missing or invalid request header",
        )
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            message,
        )
    }
    #[allow(dead_code)] // kept for parity with Node error helpers; ratelimit.rs builds its own response
    pub fn rate_limited() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "Too many requests. Try again later.",
        )
    }

    /// Map a `sqlx::Error` into the Node-style 500 envelope.
    pub fn from_db(err: sqlx::Error, development: bool) -> Self {
        let message = if development {
            err.to_string()
        } else {
            "Internal server error".to_string()
        };
        Self::internal(message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = json!({
            "code": self.code,
            "message": self.message,
        });
        if let Some(details) = self.details {
            error["details"] = details;
        }
        (self.status, Json(json!({ "ok": false, "error": error }))).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

/// `{ ok: true, data: <data> }` — `src/utils/http.js::ok`.
pub fn ok<T: Serialize>(data: T) -> Json<Value> {
    match serde_json::to_value(data) {
        Ok(value) => Json(json!({ "ok": true, "data": value })),
        Err(err) => Json(json!({
            "ok": false,
            "error": { "code": "INTERNAL", "message": err.to_string() }
        })),
    }
}

/// Helper for handlers that need to return the plain 404 used by the global fallback.
pub fn no_route(method: &str, path: &str) -> ApiError {
    ApiError::not_found(format!("No route: {} {}", method, path))
}

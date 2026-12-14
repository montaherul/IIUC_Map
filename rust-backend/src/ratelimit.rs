//! In-process rate limiting, mirroring the two `express-rate-limit` instances
//! in `src/server.js`: 300/60s for `/api` and 30/15min for the auth endpoints.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{header::CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::state::AppState;

/// `(reset_at_unix_ms, request_count)` per `IP + limiter` key.
type Window = (u64, u32);

static BUCKETS: OnceLock<Mutex<HashMap<String, Window>>> = OnceLock::new();

fn buckets() -> &'static Mutex<HashMap<String, Window>> {
    BUCKETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

struct Decision {
    allowed: bool,
    remaining: u32,
    /// Seconds until the current window resets (draft-6 `RateLimit-Reset`).
    reset_seconds: u64,
}

/// Fixed-window counter. The lock is held only for the map update.
fn record(key: String, limit: u32, window_ms: u64) -> Decision {
    let now = now_ms();
    let mut map = buckets()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry = map.entry(key).or_insert((now + window_ms, 0));
    if now >= entry.0 {
        // A new window starts lazily on the first request after the reset.
        *entry = (now + window_ms, 0);
    }
    if entry.1 >= limit {
        return Decision {
            allowed: false,
            remaining: 0,
            reset_seconds: entry.0.saturating_sub(now).div_ceil(1000),
        };
    }
    entry.1 += 1;
    Decision {
        allowed: true,
        remaining: limit - entry.1,
        reset_seconds: entry.0.saturating_sub(now).div_ceil(1000),
    }
}

/// With `TRUST_PROXY=1` (Express `trust proxy 1`) the leftmost `X-Forwarded-For`
/// entry is the client. Otherwise the socket peer address is used, matching
/// Express's `req.ip`.
fn client_ip(state: &AppState, req: &Request) -> String {
    if state.config.trust_proxy {
        if let Some(forwarded) = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
        {
            if let Some(ip) = forwarded
                .split(',')
                .next()
                .map(str::trim)
                .filter(|ip| !ip.is_empty())
            {
                return ip.to_string();
            }
        }
    }
    req.extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn insert_header(headers: &mut HeaderMap, name: HeaderName, value: impl ToString) {
    if let Ok(value) = HeaderValue::from_str(&value.to_string()) {
        headers.insert(name, value);
    }
}

fn apply_headers(response: &mut Response, limit: u32, decision: &Decision, window_seconds: u64) {
    let headers = response.headers_mut();
    insert_header(
        headers,
        HeaderName::from_static("ratelimit-limit"),
        limit,
    );
    insert_header(
        headers,
        HeaderName::from_static("ratelimit-remaining"),
        decision.remaining,
    );
    insert_header(
        headers,
        HeaderName::from_static("ratelimit-reset"),
        decision.reset_seconds,
    );
    insert_header(
        headers,
        HeaderName::from_static("ratelimit-policy"),
        format!("{limit};w={window_seconds}"),
    );
}

/// `express-rate-limit`'s default plain-text 429 for `/api`.
fn plain_rejection(limit: u32, decision: &Decision, window_seconds: u64) -> Response {
    let mut response = Response::builder()
        .status(StatusCode::TOO_MANY_REQUESTS)
        .header(CONTENT_TYPE, "text/plain")
        .body(Body::from("Too many requests, please try again later."))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    apply_headers(&mut response, limit, decision, window_seconds);
    response
}

/// Auth limiter's custom JSON envelope.
fn json_rejection(limit: u32, decision: &Decision, window_seconds: u64) -> Response {
    let body = json!({
        "ok": false,
        "error": {
            "code": "RATE_LIMITED",
            "message": "Too many requests. Try again later."
        }
    })
    .to_string();
    let mut response = Response::builder()
        .status(StatusCode::TOO_MANY_REQUESTS)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    apply_headers(&mut response, limit, decision, window_seconds);
    response
}

/// 300 requests per 60 seconds per client IP.
pub async fn api_limit(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let key = format!("api:{}", client_ip(&state, &req));
    let decision = record(key, 300, 60_000);
    if !decision.allowed {
        return plain_rejection(300, &decision, 60);
    }
    let mut response = next.run(req).await;
    apply_headers(&mut response, 300, &decision, 60);
    response
}

/// 30 requests per 15 minutes per client IP (login + register).
pub async fn auth_limit(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let key = format!("auth:{}", client_ip(&state, &req));
    let decision = record(key, 30, 900_000);
    if !decision.allowed {
        return json_rejection(30, &decision, 900);
    }
    let mut response = next.run(req).await;
    apply_headers(&mut response, 30, &decision, 900);
    response
}

/// Name used in `INTERFACES.md`; identical to [`api_limit`].
#[allow(dead_code)]
pub async fn api_rate_limit(
    state: State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    api_limit(state, req, next).await
}

/// Name used in `INTERFACES.md`; identical to [`auth_limit`].
#[allow(dead_code)]
pub async fn auth_rate_limit(
    state: State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    auth_limit(state, req, next).await
}

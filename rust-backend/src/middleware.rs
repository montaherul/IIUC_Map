//! Cross-cutting HTTP middleware, ported from the Phase 0 middleware plan:
//! helmet headers, CORS, the vendored Socket.IO client and Node's OPTIONS 204.

use std::{sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::Request,
    http::{header, HeaderName, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;

fn set_header(headers: &mut axum::http::HeaderMap, name: &'static str, value: &'static str) {
    headers.insert(
        HeaderName::from_static(name),
        HeaderValue::from_static(value),
    );
}

/// Helmet with `contentSecurityPolicy: false` and
/// `referrerPolicy: strict-origin-when-cross-origin`. No CSP is emitted.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();

    set_header(headers, "cross-origin-opener-policy", "same-origin");
    set_header(headers, "cross-origin-resource-policy", "same-origin");
    set_header(headers, "origin-agent-cluster", "?1");
    set_header(headers, "referrer-policy", "strict-origin-when-cross-origin");
    set_header(
        headers,
        "strict-transport-security",
        "max-age=15552000; includeSubDomains",
    );
    set_header(headers, "x-content-type-options", "nosniff");
    set_header(headers, "x-dns-prefetch-control", "off");
    set_header(headers, "x-download-options", "noopen");
    set_header(headers, "x-frame-options", "SAMEORIGIN");
    set_header(headers, "x-permitted-cross-domain-policies", "none");
    set_header(headers, "x-xss-protection", "0");
    headers.remove(HeaderName::from_static("x-powered-by"));

    response
}

/// Serve the vendored Socket.IO client at the exact path the browser requests
/// from `ensureSocketClient()` in `public/pages/map.html`.
pub async fn serve_socket_client(req: Request, next: Next) -> Response {
    if req.uri().path() == "/socket.io/socket.io.js" {
        return Response::builder()
            .status(StatusCode::OK)
            .header(
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            )
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(
                &include_bytes!("../vendor/socket.io.min.js")[..],
            ))
            .expect("static socket.io response is valid");
    }
    next.run(req).await
}

/// Allowlisted origins only; credentials enabled, fixed methods/headers,
/// preflight cached for 600 seconds, and `Vary: Origin` on responses.
pub fn cors_layer(config: &Arc<Config>) -> CorsLayer {
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("x-requested-with"),
            header::ACCEPT,
        ])
        .max_age(Duration::from_secs(600))
        .vary(tower_http::cors::Vary::default())
}

/// Node answers every preflight with an empty 204, allowlisted origin or not.
pub async fn options_204(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        return (StatusCode::NO_CONTENT, Body::empty()).into_response();
    }
    next.run(req).await
}

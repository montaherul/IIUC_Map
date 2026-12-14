# Shared interfaces for parallel implementation (do not edit)

All modules are part of the `iiuc-map-server` binary crate. `main.rs` declares:
```
pub mod config; pub mod tiles; pub mod error; pub mod state; pub mod db; pub mod auth;
pub mod validation; pub mod ratelimit; pub mod sockets;
pub mod routes; pub mod services;
```

## `crate::error` (already implemented — use it, do not change)
- `ApiError { status: StatusCode, code: &'static str, message: String, details: Option<Value> }`
- constructors: `ApiError::new(status, code, msg)`, `::validation(msg)`, `::validation_details(msg, max)`, `::unauthorized()`, `::unauthorized_session()`, `::forbidden()`, `::forbidden_message(msg)`, `::not_found(msg)`, `::conflict(msg)`, `::csrf()`, `::internal(msg)`, `::rate_limited()`, `::from_db(err, development)`, `.with_details(Value)`.
- `pub type ApiResult<T> = Result<T, ApiError>;`
- `pub fn ok<T: Serialize>(data: T) -> axum::Json<serde_json::Value>` → `{ok:true,data}`.
- `pub fn no_route(method, path) -> ApiError`.

## `crate::state` (already implemented — use it, do not change)
- `AppState { config: Arc<Config>, db: SqlitePool, session_db: SqlitePool, io: Arc<OnceLock<SocketIo>>, events: broadcast::Sender<ServerEvent> }`
- `AppState::emit(&self, ServerEvent)`
- `ServerEvent::{ LocationRemoved{user_id:i64, reason:Option<String>}, LocationUpdated{payload:Value, audience:String, viewer_ids:Vec<i64>}, MarkerCreated(Value), MarkerUpdated(Value), MarkerDeleted(i64) }`

## `crate::config` (must be implemented by the config agent)
```rust
pub struct Config {
    pub root: PathBuf,              // repo root (parent of rust-backend)
    pub node_env: String,           // NODE_ENV, default "development"
    pub port: u16,                  // PORT, default 3000
    pub host: String,               // HOST, default "127.0.0.1"
    pub base_url: String,           // BASE_URL, default "http://localhost:3000" (read only)
    pub app_name: String,           // APP_NAME, default "IIUC Live Campus Map"
    pub session_secret: String,     // SESSION_SECRET, default "dev-insecure-secret-change-me"
    pub database_path: PathBuf,     // DATABASE_PATH, default <root>/data/app.db
    pub session_db_path: PathBuf,   // SESSION_DB_PATH, default <root>/data/sessions.db
    pub trust_proxy: bool,          // TRUST_PROXY == "1"
    pub cors_origins: Vec<String>,  // CORS_ORIGINS else CORS_ORIGIN else ["http://localhost:3000"]
    pub cookie_same_site: String,   // "lax"|"strict"|"none", default "lax"
    pub cookie_secure: bool,        // auto: sameSite==none || NODE_ENV==production
    pub cookie_domain: Option<String>,
    pub session_cookie_name: String,// default "connect.sid"
    pub stale_sweep_ms: u64,        // default 30000
    pub registration_enabled: bool, // REGISTRATION_ENABLED != "0", default true
    pub admin_bootstrap_email: String,
    pub admin_bootstrap_password: String,
    pub tiles: crate::tiles::TileConfig,
}
impl Config { pub fn load() -> anyhow::Result<Self> }
```

## `crate::tiles` (must be implemented by the config agent)
```rust
pub struct Provider {
    pub id: String, pub label: String, pub url_template: String, pub attribution: String,
    pub min_zoom: i64, pub max_zoom: i64, pub policy_url: String, pub policy_summary: String,
    pub requires_referer: bool,
}
pub struct TileConfig {
    pub default_provider_id: String, pub providers: Vec<Provider>,
    pub referrer_policy: String,   // "strict-origin-when-cross-origin"
    pub error_threshold: i64,      // 1..50 default 6
    pub offline_fallback: bool,    // true
}
impl TileConfig { pub fn build_from_env() -> anyhow::Result<Self>; pub fn to_public(&self) -> serde_json::Value }
```
`to_public()` key order/id: `defaultProvider, referrerPolicy, errorThreshold, offlineFallback, providers:[{id,label,urlTemplate,attribution,minZoom,maxZoom,policyUrl,policySummary,requiresReferer}]`. Use `serde_json::json!` with a `serde_json::Map` to preserve order (insert in this order); `json!` macro preserves object insertion order when `preserve_order` is NOT enabled only by literal order — for arrays of maps built from structs, build `Map::new()` and insert fields in order.

## `crate::auth` (Phase 3 agent)
Must expose:
- `CurrentUser { id: i64, email: String, display_name: String, role: String, is_active: bool, approval_status: String }` (Clone, Serialize)
- `pub async fn load_user_middleware(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Result<Response, ApiError>` — reads named cookie from `req.headers()`, looks up session row in `state.session_db` (`sessions` table with columns `id TEXT PRIMARY KEY, user_id INTEGER NOT NULL, expires_at TEXT NOT NULL`), checks expiry, loads user from `state.db`, inserts `CurrentUser` into request extensions, always calls `next.run(req)`. Unauthenticated requests must still reach handlers (handlers call `require_auth`).
- `pub fn require_auth(ext: &axum::http::Extensions) -> ApiResult<CurrentUser>` → `UNAUTHORIZED 'Authentication required'`.
- `pub fn require_role(ext: &axum::http::Extensions, roles: &[&str]) -> ApiResult<CurrentUser>` → `FORBIDDEN 'Insufficient role'`.
- `pub async fn create_session(state: &Arc<AppState>, user_id: i64) -> ApiResult<String>` → token.
- `pub async fn destroy_session(state: &Arc<AppState>, token: &str) -> ApiResult<()>`.
- `pub fn session_cookie(&self...) -> String` helper or a function `pub fn build_cookie(config: &Config, token: &str, clear: bool) -> String` returning a full `Set-Cookie` value with `HttpOnly; Path=/; Max-Age=28800` (clear → `Max-Age=0`), `SameSite=<lax|strict|none>`, `Secure` when config.cookie_secure, `Domain` when set.
- Socket handshake helper: `pub async fn user_from_cookie(state: &Arc<AppState>, cookie_header: &str) -> Option<CurrentUser>`.

## `crate::validation` (Phase 3 agent)
Port `src/utils/validation.js` exactly; expose functions returning `ApiResult<...>` with `ApiError::validation`:
`as_string`, `normalize_email`, `validate_password`, `validate_latitude`, `validate_longitude`, `validate_accuracy`, `validate_audience`, `parse_future_expiry`, `validate_id`, `validate_bool`. Include LIMITS constants and AUDIENCES/SHARE_AUDIENCES.

## `crate::ratelimit` (Phase 3 agent)
`pub async fn api_rate_limit(...)`, `pub async fn auth_rate_limit(...)` as axum `from_fn` middlewares returning plain-text 429 for `/api` (Node behaviour) and JSON RATE_LIMITED for auth routes. Track IPs with `TRUST_PROXY` X-Forwarded-For.

## `crate::db` (Phase 2 agent)
- `pub async fn run_migrations(state: &AppState) -> anyhow::Result<()>` — same files/order/tolerance.
- `pub async fn seed(state: &AppState) -> anyhow::Result<()>`.
- `pub async fn seed_campus(state: &AppState) -> anyhow::Result<()>`.
- `pub async fn connect_pools(config: &Config) -> anyhow::Result<(SqlitePool, SqlitePool)>` — sets WAL/FK/busy_timeout.

## `crate::services` and `crate::routes` (Phase 4 agents)
Each route module exports `pub fn router(state: Arc<AppState>) -> Router` (axum 0.8). Register with `.with_state(state)` or use `State` extractor — pick one style consistently; prefer `Router::new().route(...).with_state(state)`. Put shared helpers in `crate::services::*`.

## `crate::sockets` (Phase 5 agent)
- `pub fn build_layer(state: Arc<AppState>) -> (impl Layer, SocketIo)` — actually `socketioxide::SocketIo::builder().with_state(state).build_layer()`.
- `pub fn register_handlers(io: &SocketIo, state: Arc<AppState>)`.
- `pub async fn run_sweep(state: Arc<AppState>, io: SocketIo)` — background task.
- Subscribe to `state.events` receiver and forward to socket rooms.

# Rust Conversion Plan — IIUC Live Campus Map

**Date:** 2026-12-14
**Branch:** `montaherul` (verified clean before work; nothing pushed)
**Status:** Phase 0 — audit and conversion plan only. No Rust code has been written.
**Scope:** Rust replacement for the Node backend in `src/`, living in `rust-backend/`. The Node backend stays untouched until parity passes and the maintainer explicitly approves removal.

Sources read in full: `README.md`, `docs/API.md`, `docs/SOCKET_CONTRACT.md`, `docs/SCHEMA.md`, `docs/GEOJSON.md`, `docs/KNOWN_LIMITATIONS.md`, `docs/TASK_BOARD.md`, `src/server.js`, all of `src/modules/`, `src/sockets/index.js`, `src/middleware/auth.js`, `src/utils/validation.js`, `src/db/schema.sql`, all of `src/db/migrations/`, `src/db/migrate.js`, `src/db/sqlite.js`, `src/config/env.js`, `src/config/mapTiles.js`, `scripts/seed-iiuc-campus.js`, `scripts/check-resources.js`, `tests/run.js`, `.env.example`, `.env.production.example`, `public/js/app.js`, `public/js/config.js`, the `public/pages/map.html` script section, `package.json`, `vercel.json`, `docs/BRANCH_RULES.md`, `docs/SPLIT_DEPLOYMENT.md`, `docs/TILE_403_ROOT_CAUSE.md`, `docs/MAP_TILES.md`, `data/IIUC_CAMPUS_PROVENANCE.md`.

Where docs and code disagree, **code wins** (Hard Rule 3). Every disagreement found is listed in §3.

---

## 0. Baseline verification (Node backend, before any changes)

Command: `npm test` in `D:\IIUC Map\repo` (dependencies were already installed; `node_modules` present). Output:

```
> iiuc-live-campus-map@0.1.0 test
> node tests/run.js

ok - health endpoint works
ok - public config exposes compliant tile providers and Referer policy
ok - map explorer: config, GeoJSON, and search endpoints are public
ok - auth login success and /me
ok - auth invalid credentials rejected
ok -authorization: non-admin cannot access admin stats
ok - admin can access stats and user list
ok - campus/map data: admin creates campus location and authenticated list returns it
ok - markers: authenticated user can create; owner can update
ok - GPS/location: update requires sharing enabled and validates coords
ok - privacy: viewer audience filtering hides non-authorized live locations
ok - socket contract: handlers register expected events (mock)
ok - admin: disabling user removes live location (privacy/safety)
ok - registration: pending until an admin approves, then login succeeds
ok - selected audience: only explicitly named viewers can see the point
ok - pause/resume: point is removed on pause and restored on resume
ok - stale sweep: points older than 60s are removed and reported

17/17 passed
```

(Note the leading space on `authorization: …` line above is a transcription of the TAP-style `ok - ` prefix; the real output is `ok - authorization: non-admin cannot access admin stats`.)

Command: `npm run lint` — **passed with no output** (12 `node --check` targets).

**Important baseline finding:** the docs say **16/16**, but `tests/run.js` actually contains **17** tests and prints `17/17 passed`. The extra test is `stale sweep: points older than 60s are removed and reported`. All 17 must be ported (see §7).

Toolchain check: `node --version` → `v24.19.0`. `cargo --version` → **not installed on this machine**. Rust (rustup, MSVC build tools on Windows) must be installed before Phase 1. Target MSRV is **Rust ≥ 1.94.0** (see §4).

---

## 1. Endpoint inventory (code-derived, cross-checked against `docs/API.md`)

Shared envelope (from `src/utils/http.js`):
- Success: `{ "ok": true, "data": … }` — optional top-level `meta` exists in the helper but no route passes it.
- Failure: `{ "ok": false, "error": { "code": "…", "message": "…"[, "details": …] } }`.
- All success responses are **200**. Exceptions: `OPTIONS` → 204 empty body; page redirects → 302; static files → raw content. No route returns 201 despite some admin route calls passing `201` to `send()` (the argument is ignored).

Shared codes on every `/api` route: `403 CSRF 'Missing or invalid request header'` for non-GET/HEAD/OPTIONS without `X-Requested-With: fetch` (except `NODE_ENV=test`); generic `429` for the 300/min limiter; `500 INTERNAL` (`'Internal server error'` unless `NODE_ENV=development`); `404 NOT_FOUND 'No route: <METHOD> <path>'`.

### 1.1 Public / utility

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| GET | `/api/v1/health` | public | — | `{ status:'up', service:'iiuc-live-campus-map', time:<ISO> }` | generic |
| GET | `/api/v1/config/public` | public | — | `{ appName, registrationEnabled, features:{ publicMapPreview:true, registrationApproval:true, selectedAudience:true, pauseResume:true, staleAfterMs:60000, map3d:true, mapSearch:true }, tiles:{ defaultProvider, referrerPolicy, errorThreshold, offlineFallback, providers:[{id,label,urlTemplate,attribution,minZoom,maxZoom,policyUrl,policySummary,requiresReferer}] } }` | generic |
| GET | `/api/v1/map/config` | public | — | `{ map:{ center, zoom, bounds, minZoom:13, maxZoom:19, pitch:0, bearing:0 }, data:<metadata>, tiles:<public tile config> }` | generic, 500 on GeoJSON read/parse |
| GET | `/api/v1/map/geojson` | public | — | `{ geojson:<FeatureCollection>, metadata:<metadata> }`; header `Cache-Control: public, max-age=300` | generic |
| GET | `/api/v1/map/search?q=&limit=` | public | `q` (empty → empty result), `limit` clamped `1..50`, default 20 | `{ items:[{id,name,kind,category,description,source,center,bbox,score}], query, total }` | generic |

### 1.2 Auth

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| POST | `/api/v1/auth/register` | public | `{ email, password, displayName, role?, termsAccepted, studentId? }` (`studentId` accepted but ignored); explicit `password === confirmPassword` check if both present | `{ user:<safeUser>, pending:true }`; **no session** | `400 VALIDATION 'Passwords do not match'` + validation messages, `403 REG_DISABLED 'Registration disabled'`, `409 CONFLICT 'Registration could not be completed'`, CSRF, 429, 500 |
| POST | `/api/v1/auth/login` | public | `{ email, password }` | `{ user:<safeUser> }`; sets session cookie | `400 VALIDATION` (bad email), `401 INVALID_CREDENTIALS 'Invalid credentials'`, `403 REGISTRATION_PENDING 'Your account is awaiting administrator approval'`, `403 REGISTRATION_REJECTED 'Your registration request was declined'`, `403 ACCOUNT_DISABLED 'This account is disabled'`, CSRF (effectively required — see §3), `429 RATE_LIMITED 'Too many requests. Try again later.'`, generic 429 |
| POST | `/api/v1/auth/logout` | any auth | — | `{ loggedOut:true }`; destroys session, clears cookie | `401 UNAUTHORIZED`, CSRF, 429, 500 |
| GET | `/api/v1/auth/me` | any auth | — | `{ user:<safeUser> }` from a fresh DB row | `401 UNAUTHORIZED 'Authentication required'`, `401 UNAUTHORIZED 'Session is no longer active'`, 429, 500 |

`safeUser` = `{ id, email, display_name, role, is_active, approval_status }`.

### 1.3 Campus

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| GET | `/api/v1/campus` | any auth | `q`, `categoryId`, `verifiedOnly` (`1`/`true`), `limit` ≤500 (default 200), `offset`, `includeInactive` | `{ items:[{ id, name, description, latitude, longitude, boundary_geojson, category_id, source, verified_at, is_verified, is_active, created_by, created_at, updated_at, category_name, created_by_name, aliases:[] }] }` | 401, 429, 500 |
| POST | `/api/v1/campus` | admin | `name`, `latitude`, `longitude`, `description?`, `categoryId?`, `source?`, `verifiedAt?`, `isVerified?`, `isActive?`, `aliases?` | `{ item:<row> }`; audit `campus.create` | 401, `403 FORBIDDEN 'Insufficient role'`, `400 VALIDATION 'name and valid coordinates required'`, `'Invalid coordinates'`, CSRF, 429 |
| PATCH | `/api/v1/campus/:id` | admin | partial of above | `{ item }`; audit `campus.update` | 401, 403, `404 NOT_FOUND 'Campus location not found'`, `400 VALIDATION 'Invalid coordinates'`, CSRF |
| DELETE | `/api/v1/campus/:id` | admin | param `id` | `{ deleted:true }` (soft delete `is_active=0`); audit `campus.remove` | 401, 403, 404, CSRF |

### 1.4 Categories

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| GET | `/api/v1/categories` | any auth | `kind` (`campus`\|`marker`), `q` (≤200), `includeInactive` | `{ items:[{ id, name, kind, is_active, icon, colour, sort_order }] }` | 401, `400 VALIDATION 'kind is invalid'`, 429 |
| POST | `/api/v1/categories` | admin | `{ name, kind }` — `icon`/`colour`/`sortOrder` **ignored** | `{ item }`; audit `category.create` | 401, 403, `400 VALIDATION` (`name is required`/`name must be a string`/`name exceeds maximum length`/`kind must be campus or marker`), `409 CONFLICT 'Category already exists for that kind'`, CSRF |
| PATCH | `/api/v1/categories/:id` | admin | `name?`, `kind?`, `isActive?` only | `{ item }`; audit `category.update` | 401, 403, `404 NOT_FOUND 'Category not found'`, 400, 409, CSRF |
| DELETE | `/api/v1/categories/:id` | admin | param `id`; query `reassignTo` accepted but **ignored** | `{ deleted:true }` (soft deactivate, no reassignment); audit `category.remove` | 401, 403, 404, `409 CONFLICT 'Category is referenced and cannot be deleted; reassign or deactivate references'`, CSRF |

### 1.5 Markers

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| GET | `/api/v1/markers` | any auth | `q`, `categoryId`, `owner`, `limit` ≤500, `offset`, `includeAliases` | `{ items:[{ m.*, category_name, owner_name, aliases }] }` | 401, 429 |
| POST | `/api/v1/markers` | any auth | `{ title, latitude, longitude, description?, categoryId?, aliases? }`; owner = caller | `{ item }`; audit `marker.create`; socket `marker:created` | 401, `400 VALIDATION 'title and valid coordinates required'`, `'Invalid coordinates'`, CSRF |
| PATCH | `/api/v1/markers/:id` | owner or admin | partial `title`, `description`, `latitude`, `longitude`, `categoryId`, `aliases` | `{ item }`; audit `marker.update`; socket `marker:updated` | 401, `404 NOT_FOUND 'Marker not found'`, `403 FORBIDDEN 'Not marker owner'`, 400 VALIDATION, CSRF |
| DELETE | `/api/v1/markers/:id` | owner or admin | param `id` | `{ deleted:true }`; audit `marker.delete`; socket `marker:deleted {id:<number>}` | 401, 404, 403, CSRF |

### 1.6 Live location (every route requires auth)

| Method | Path | Auth | Request fields | Response `data` | Errors |
|---|---|---|---|---|---|
| GET | `/api/v1/location/status` | any auth | — | `{ prefs, location, staleAfterMs:60000 }` — **no wrapper inside `data`**; `location:null` if stale | 401, 429 |
| GET | `/api/v1/location/prefs` | any auth | — | `{ prefs:<sharing row + selectedUserIds + paused> }` | 401, 429 |
| GET | `/api/v1/location/audience-candidates` | any auth | — | `{ items:[{ id, display_name, email, role }] }` (active, approved, ≠ caller) | 401, 429 |
| POST | `/api/v1/location/prefs` | any auth | `{ isSharing, audience?, expiresAt?, durationMinutes?, selectedUserIds? }` | `{ prefs }`; if sharing off emits `location:removed` reason `stopped` | 401, `400 VALIDATION` (all validation messages incl. `'Select a valid sharing audience'`), CSRF |
| POST | `/api/v1/location/update` | any auth | `{ latitude, longitude, accuracy? }` | `{ location:<row>, prefs }` **or** `{ throttled:true, retryAfterMs:<1..1000> }` on throttle | 401, 400 VALIDATION, `403 NOT_SHARING 'Sharing not enabled'`, `403 PAUSED 'Sharing is paused'`, `403 EXPIRED 'Sharing expired'`, CSRF |
| POST | `/api/v1/location/pause` | any auth | — | `{ paused:true, prefs }`; emits `location:removed` reason `paused` | 401, 400, CSRF |
| POST | `/api/v1/location/resume` | any auth | `{ audience?, expiresAt?, durationMinutes?, selectedUserIds? }` (`isSharing:true` forced) | `{ resumed:true, prefs }` | 401, 400, CSRF |
| POST | `/api/v1/location/stop` | any auth | — | `{ stopped:true, prefs }`; emits `location:removed` reason `stopped`; clears REST throttle entry | 401, 400, CSRF |
| GET | `/api/v1/location/visible` | any auth | — | `{ items:[{ userId, displayName, role, audience, latitude, longitude, accuracy, recordedAt, expiresAt }] }` | 401, 429 |

### 1.7 Admin (every route requires role `admin`)

| Method | Path | Request fields | Response `data` | Notable errors |
|---|---|---|---|---|
| GET | `/api/v1/admin/stats` | — | `{ stats:{ users, activeUsers, pendingUsers, campusLocations, markers, liveSharing, sharingEnabled, auditLogs, categories, usersByRole, socketClients, generatedAt } }` | 401, 403 |
| GET | `/api/v1/admin/users` | `q`, `role`, `active` (`0`/`1`), `status`, `limit` 1..500, `offset` | `{ items, total, limit, offset, path:'/users' }` | 401, 403, 400 |
| POST | `/api/v1/admin/users` | `{ email, password, displayName\|display_name, role }` | `{ item }`; audit `user.create` | `400 VALIDATION 'Role must be admin, teacher or student'`, `409 CONFLICT 'A user with that email already exists'` |
| GET | `/api/v1/admin/users/:id` | param `id` | `{ item }` | `404 NOT_FOUND 'User not found'`, `400 VALIDATION 'id is invalid'` |
| PATCH | `/api/v1/admin/users/:id` | one of `role`, `isActive`, `displayName`/`email` (branch order role → isActive → name/email) | `{ item }`; audit `user.role_change`/`enable`/`disable`/`update` | `400 VALIDATION 'Provide role, isActive, displayName or email'`/`'Unknown role'`, `404 NOT_FOUND 'Not found'`, 409, `403 FORBIDDEN 'Cannot disable own account'`/`'Cannot demote own admin account'`/`'Cannot deactivate the last active admin'`/`'Cannot demote the last active admin'` |
| POST | `/api/v1/admin/users/:id/approve` | param `id` | `{ item }`; audit `user.approve` | 404, 400 |
| POST | `/api/v1/admin/users/:id/reject` | param `id`, body `reason?` ≤500 | `{ item }`; audit `user.reject` | `403 FORBIDDEN 'Cannot reject own account'`/`'Cannot reject the last active admin'`, 404, 400 |
| DELETE | `/api/v1/admin/users/:id` | param `id` | `{ item }` (soft disable, live row deleted); audit `user.disable` | 403 self/last-admin, 404, 400 |
| POST | `/api/v1/admin/users/:id/password-reset` | param `id` | `{ item, tempPassword }` (`crypto.randomBytes(9).toString('base64url')`); audit `user.password_reset` | 404, 400 |
| GET | `/api/v1/admin/campus` | `q`, `categoryId`, `active` (`all`/`0`/default active), `verifiedOnly`, `limit`, `offset` | `{ items }` | 400 |
| POST | `/api/v1/admin/campus` | campus create fields | `{ item }`; audit `campus.create` | 400, CSRF |
| PATCH | `/api/v1/admin/campus/:id` | partial campus fields | `{ item }`; audit `campus.update` | `404 NOT_FOUND 'Not found'`, 400 |
| DELETE | `/api/v1/admin/campus/:id` | param `id` | `{ deleted:true }`; audit `campus.remove` | 404, 400 |
| GET | `/api/v1/admin/markers` | `q`, `categoryId`, `active` (`0`/`all`/default active), `limit`, `offset` | `{ markers:{ items, total, limit, offset, path:'/markers' } }` | 429 |
| GET | `/api/v1/admin/markers/:id` | param `id` | `{ item }` | `404 NOT_FOUND 'Marker not found'`, `400 VALIDATION 'markerId is invalid'` |
| PATCH | `/api/v1/admin/markers/:id` | only `isActive` → toggle; otherwise `{title?, description?, latitude?, longitude?, categoryId?, isActive?}` | `{ item }`; audit `marker.update`/`disable`/`enable` | 404, 400 |
| DELETE | `/api/v1/admin/markers/:id` | param `id`; query `active=1`\|`true` → **reactivate**, else deactivate | `{ item:<row> }` (NOT `{deleted:true}`); audit `marker.disable`/`enable` | 404, 400 |
| GET | `/api/v1/admin/categories` | `kind`, `active` (`all`/`0`/default) | `{ items }` | `400 VALIDATION 'kind is invalid'` |
| POST | `/api/v1/admin/categories` | `{ name, kind }` | `{ item }`; audit `category.create` | 400, 409 |
| PATCH | `/api/v1/admin/categories/:id` | `{ name?, kind?, isActive? }` | `{ item }`; audit `category.update` | 404, 400, 409 |
| DELETE | `/api/v1/admin/categories/:id` | param `id`; `reassignTo` ignored | `{ deleted:true }`; audit `category.remove` | 404, 409 |
| GET | `/api/v1/admin/audit` | `limit`, `offset`, `actorUserId`, `action`, `targetType`, `q` | `{ items:[{ id, actor_user_id, action, target_type, target_id, details, created_at, actor_name, actor_email }] }` | 401, 403 |
| GET | `/api/v1/admin/locations` | — | `{ totalUsers, activeUsers, sharingUsers, notSharingUsers, livePoints, stalePoints, expiredPoints, byAudience, byRole, staleAfterMs:60000, generatedAt }` — **no wrapper inside `data`** | 401, 403 |
| GET | `/api/v1/admin/locations/:userId` | param `userId`; query **`reason` required** (non-empty ≤500) | `{ item:{ user, prefs, location, lookedUpAt } }`; audit `location.admin_lookup` | `400 VALIDATION 'reason is required for individual location lookup'`/`'userId is invalid'`, 404 |
| GET | `/api/v1/admin/settings` | — | `{ settings:{ key:value } }` | 401, 403 |
| GET | `/api/v1/admin/settings/:key` | param `key` | `{ setting:{ key, value } }` | 401, 403 |
| PUT | `/api/v1/admin/settings/:key` | param `key`, body `{ value }` (objects JSON-stringified) | `{ setting:{ key, value } }`; audit `setting.update` | `400 VALIDATION 'key is required'`/`'key must be a string'`/`'key exceeds maximum length'`, CSRF |
| GET | `/api/v1/admin/system-health` | — | `{ health:{ status, db:{status,latencyMs}, socket:{status,clients}, uptimeSeconds, version, lastBackup:null, checkedAt, memory:{rssMb,heapUsedMb}, databaseSizeBytes } }` | 401, 403 |

### 1.8 Audit (separate router)

| Method | Path | Auth | Request | Response `data` |
|---|---|---|---|---|
| GET | `/api/v1/audit` | admin | `limit`, `offset`, `actorUserId`, `action`, `targetType`, `q` | `{ items:[...] }` — same item shape as `/admin/audit` |

### 1.9 Static files and page routes (non-JSON)

`express.static(public)` is mounted before the page routes. Page routes:

| Path | Serves | Guard |
|---|---|---|
| `/` | `public/pages/index.html` | none |
| `/login` | `public/pages/login.html` | none |
| `/register` | `public/pages/register.html` | if registration off → 302 `/login?registration=disabled` |
| `/map` | `public/pages/map.html` | none |
| `/map3d` | `public/pages/map3d.html` | none |
| `/explore` | `public/pages/map3d.html` | none |
| `/dashboard`, `/live-location`, `/profile`, `/settings` | **`public/pages/map.html`** (all four) | none (`pageRequireAuth` is defined but never used) |
| `/admin` | `public/pages/admin.html` | 302 `/login?reason=session` if unauthenticated; 302 `/map` if not admin |
| `/admin/{dashboard,users,campus,categories,markers,locations,logs,settings,system-health}` | `public/pages/admin/<page>.html` | same admin guard |

### 1.10 Validation rules (`src/utils/validation.js`) — port verbatim

Limits: `email 254, passwordMin 8, passwordMax 128, displayName 100, title 120, description 2000, categoryName 80, campusName 160, source 300, reason 500, audienceMax 30, selectedAudienceMax 100, accuracyMaxMeters 100000, expiryMaxDays 1, geoJsonMaxBytes 200000`.

- `AUDIENCES = {none, students, teachers, all_authenticated, campus, selected}`; `SHARE_AUDIENCES` excludes `none`.
- `asString(v, field, {required, max, trim})`: null/'' → `'<field> is required'`; non-string → `'<field> must be a string'`; over max → `'<field> exceeds maximum length'` with `details:{max}`.
- `normalizeEmail`: lowercase, `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`, else `'email is invalid'`.
- `validatePassword`: `'password is required'`/`'password must be a string'`/`'password must be at least 8 characters'`/`'password exceeds maximum length'`; no complexity rule; no trimming.
- `toFiniteNumber`: numeric strings accepted; non-finite → `'<field> must be a finite number'`.
- `validateLatitude`: bounds `[-90,90]`, message `'latitude must be between -90 and 90'`; `validateLongitude` bounds `[-180,180]`.
- `validateAccuracy`: `'accuracy must be positive'` (≤0), `'accuracy exceeds maximum'` (>100000).
- `validateAudience`: trim+lowercase, `'audience is required'`/`'audience is invalid'`.
- `parseFutureExpiry`: ISO parse; `'expiresAt must be a valid UTC/ISO timestamp'`, `'expiresAt must be in the future'`, `'expiresAt exceeds maximum duration'` (max 1 day); `durationMinutes` positive integer ≤1440, else `'durationMinutes must be a positive integer'`/`'durationMinutes exceeds maximum duration'`.
- `validateId`: positive finite integer else `'<field> is invalid'`.
- `validateRing`/`validatePolygonCoords`/`validateGeoJson`: `>=4` positions, each `[lng,lat]`, closed ring, Polygon/MultiPolygon only, ≤200000 bytes; exported but unused by routes.
- Location service additions: `selectedUserIds` must be an array of positive integers, ≤100 unique, `'selectedUserIds must be an array'`/`'selectedUserIds contains an invalid user id'`/`'selectedUserIds exceeds the maximum of 100'`; each selected user must exist, not self, active, approved, else `'One or more selected users are unavailable'`; empty selection → `'Select at least one person for the selected audience'`.
- `isStale`: `now - ms > 60000` (strict `>`); sweep deletes `recorded_at <= now - 60s` (inclusive) and expired rows.

### 1.11 Middleware order (`src/server.js`) — must be reproduced

1. `mkdir` session DB dir.
2. `express()` + `http.Server` + `new Socket.IO Server(server, {cors:{origin:config.corsOrigins, credentials:true}})`.
3. `TRUST_PROXY=1` → `app.set('trust proxy', 1)`.
4. `helmet({contentSecurityPolicy:false, referrerPolicy:{policy:'strict-origin-when-cross-origin'}})`. Exact emitted headers: `Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Resource-Policy: same-origin`, `Origin-Agent-Cluster: ?1`, `Referrer-Policy: strict-origin-when-cross-origin`, `Strict-Transport-Security: max-age=15552000; includeSubDomains`, `X-Content-Type-Options: nosniff`, `X-DNS-Prefetch-Control: off`, `X-Download-Options: noopen`, `X-Frame-Options: SAMEORIGIN`, `X-Permitted-Cross-Domain-Policies: none`, `X-XSS-Protection: 0`; `X-Powered-By` removed; **no CSP**.
5. CORS: allowlisted `Origin` reflected (not `*`), `Vary: Origin`, `Access-Control-Allow-Credentials: true`, methods `GET,POST,PUT,PATCH,DELETE,OPTIONS`, headers `Content-Type, X-Requested-With, Accept`, max-age `600`; unknown origins get no CORS headers; **every** `OPTIONS` → 204 empty body.
6. `express.json({limit:'100kb'})` + `express.urlencoded({extended:false})`.
7. Session: `connect.sid`, `resave:false`, `saveUninitialized:false`, cookie `{httpOnly:true, sameSite, secure, domain, maxAge:8h}`.
8. `attachUser` copies `session.user` → `req.user`.
9. `app.use('/api', rateLimit({windowMs:60000, limit:300, standardHeaders:true, legacyHeaders:false}))` — **plain-text 429 body**, no JSON envelope.
10. `app.use('/api', csrfGuard)` — safe methods pass; `NODE_ENV=test` bypasses; exact header `'fetch'`.
11. Auth limiters on `/api/v1/auth/login` and `/register`: 30 / 15 min, JSON `RATE_LIMITED` envelope.
12. Feature flags hard-coded; no other middleware.
13. **No morgan** — `morgan` is a dependency but never imported; there is no request-log format to replicate. We will add a comparable access log via `tower_http::trace::TraceLayer` and note the deliberate addition.

### 1.12 Environment variables (verified from `src/config/env.js` and `src/config/mapTiles.js`)

| Variable | Default | Notes |
|---|---|---|
| `NODE_ENV` | `development` | Controls cookie-secure default, CSRF bypass in `test`, and 500-message verbosity. **Not in the prompt's list but required** (see §8). |
| `PORT` / `HOST` | `3000` / `127.0.0.1` | |
| `BASE_URL` | `http://localhost:3000` | Read but **never used** in code. |
| `APP_NAME` | `IIUC Live Campus Map` | In `/config/public`. |
| `SESSION_SECRET` | `dev-insecure-secret-change-me` | No fail-fast in code — see §3 / §8. |
| `DATABASE_PATH` / `SESSION_DB_PATH` | `./data/app.db` / `./data/sessions.db` | Resolved against repo root. |
| `TRUST_PROXY` | `0` | `=== '1'` enables trust proxy. |
| `CORS_ORIGINS` / `CORS_ORIGIN` | falls back to `http://localhost:3000` | `CORS_ORIGINS` wins; comma-split. |
| `COOKIE_SAMESITE` | `lax` | `lax\|strict\|none`, invalid → `lax`. |
| `COOKIE_SECURE` | auto | `true` if `sameSite=none` or `NODE_ENV=production`; else false; explicit `1/true/yes` overrides. |
| `COOKIE_DOMAIN` | empty → `undefined` | |
| `SESSION_COOKIE_NAME` | `connect.sid` | |
| `STALE_SWEEP_MS` | `30000` | `Number(...) || 30000`. |
| `REGISTRATION_ENABLED` | `1` | gates register + `/register` page. |
| `ADMIN_BOOTSTRAP_EMAIL` / `ADMIN_BOOTSTRAP_PASSWORD` | `''` | both required to seed admin. |
| `TILE_PROVIDER` | `osm-standard` | unknown → warn + fallback. |
| `TILE_PROVIDERS_JSON` | `''` | JSON object/array of extra/override providers. |
| `TILE_URL_TEMPLATE` / `TILE_ATTRIBUTION` | `''` | HTTPS-only (localhost exception), no `{s}`, requires `{z}/{x}/{y}`. |
| `TILE_MIN_ZOOM` / `TILE_MAX_ZOOM` | provider defaults `0` / `19` | ints `0..22` / `min..24`. |
| `TILE_ERROR_THRESHOLD` | `6` | int `1..50`; invalid → startup error. |

Built-in providers: `osm-standard` (`https://tile.openstreetmap.org/{z}/{x}/{y}.png`, requires Referer) and `osm-de` (`https://tile.openstreetmap.de/{z}/{x}/{y}.png`). Referrer policy used by helmet: `strict-origin-when-cross-origin` (OSM tiles 403 without Referer — see `docs/TILE_403_ROOT_CAUSE.md`).

Dead/unwired code that must NOT be ported as API: `src/modules/search/service.js`, `src/modules/boundaries/service.js`, `src/modules/users/service.js`, `src/modules/users/routes.js`; `validateBool`/`validateGeoJson` exported but unused.

---

## 2. Socket.IO inventory (code-derived, cross-checked against `docs/SOCKET_CONTRACT.md`)

### 2.1 Handshake authentication

1. `io.use((socket,next) => sessionMiddleware(socket.request, {}, next))` — Express session invoked on the upgrade request; cookie from `Cookie: connect.sid=…`.
2. `const user = socket.request.session?.user`; if absent → `next(new Error('UNAUTHORIZED'))`. Otherwise `socket.user = user`.
3. On `connection`: redundant `assertAuthenticated(socket.user)`; on failure `socket.disconnect(true)`.
4. Async `freshActiveUser(id)`: `SELECT u.id,u.email,u.display_name,u.is_active,u.approval_status,r.name AS role FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?`. Reject if no row, `is_active=0`, or `(approval_status||'approved') !== 'approved'` → global `emitLocationRemoved(io, id, 'account_inactive')`, then `socket.disconnect(true)`. On success replace `socket.user` with the fresh row.
5. Handlers are registered synchronously before the async DB check resolves — events in that window use the stale session user and no rooms yet.

### 2.2 Rooms

| Room | Joined by | Used for delivery? |
|---|---|---|
| `aud:all_authenticated` | every authenticated user | Yes |
| `aud:campus` | every authenticated user | Yes |
| `user:<id>` | every authenticated user, own id | Yes — `selected` target |
| `aud:students` | student, teacher, admin | Yes |
| `aud:teachers` | teacher, admin | Yes |
| `admin` | admin only | **No** — never targeted |
| `marker:<id>` | only on `marker:join` | **No** — marker emits are global |
| `aud:selected` / `aud:none` / `aud:admin` | **never** | intentionally absent |

`canJoinAudience()` in `sockets/index.js` is dead code — do not port it as an auth rule.

### 2.3 Client → server events (8)

| Event | Payload | Validation / side effects | Ack success | Ack failure |
|---|---|---|---|---|
| `snapshot:request` | ignored | `listVisible(socket.user)`, read-only | `{ ok:true, items:<array> }` | `{ ok:false, error:<message> }` — no `code` |
| `location:status` | ignored | `getPrefs()` + raw `SELECT * FROM live_locations` (returns stale/expired rows too) | `{ ok:true, sharing, paused, audience, selectedUserIds, location:{latitude,longitude,accuracy,recordedAt,expiresAt}\|^null }` | `{ ok:false, error }` — no `code` |
| `location:update` | `{latitude, longitude, accuracy?}` — **audience never from payload** | validate lat/lng/accuracy; per-socket throttle 1000 ms | `{ ok:true }`; throttled `{ ok:true, throttled:true }` (no retryAfterMs) | `{ ok:false, error, code }` (`VALIDATION`/`NOT_SHARING`/`PAUSED`/`EXPIRED`); for `EXPIRED`/`NOT_SHARING`/`PAUSED` also emits global `location:removed` with lowercased code |
| `location:pause` | ignored | `pause()` keeps audience, deletes live row; global `location:removed` reason `paused`; socket throttle not reset | `{ ok:true, prefs }` | `{ ok:false, error }` |
| `location:resume` | `{audience?, expiresAt?, durationMinutes?, selectedUserIds?}` | `setPrefs` validation; no emit on resume | `{ ok:true, prefs }` | `{ ok:false, error, code }` |
| `location:stop` | ignored | clears prefs + recipient list + live row; resets socket throttle; global `location:removed` reason `stopped` | `{ ok:true }` | `{ ok:false, error }` |
| `marker:join` | `{markerId}` | `validateId(markerId,'markerId')` + active marker lookup; joins `marker:<id>` | `{ ok:true }` | `{ ok:false, error:'markerId is invalid'\|'Marker not found' }` |
| `marker:leave` | `{markerId}` | `validateId` only; leaves `marker:<id>` | `{ ok:true }` | `{ ok:false, error }` |

All acks optional (`if (ack)`). `marker:join`/`marker:leave` destructure in the parameter list outside `try` — null payload throws before ack; preserve or note as a benign deviation.

### 2.4 Server → client events (6)

| Event | Payload | Destination / privacy |
|---|---|---|
| `location:snapshot` | **bare array** of `{userId, displayName, role, audience, latitude, longitude, accuracy, recordedAt, expiresAt}` | connecting socket only; filtered by `listVisible(viewer)` |
| `location:updated` | same 9 fields | broad audiences → `io.to('aud:<audience>')`; `selected` → **one `io.to('user:<viewerId>')` per stored viewer**, no shared room; no emit for `none`/no prefs/not sharing |
| `location:removed` | `{ userId:<number>, reason?<string> }` (`undefined` reason dropped by JSON) | **global `io.emit`** — no audience filter; reasons: `stale`, `paused`, `stopped`, `expired`, `not_sharing`, `account_inactive` |
| `marker:created` | full marker row (incl. `is_active`, `category_name`, `owner_name`; no aliases) | global `io.emit` |
| `marker:updated` | full marker row | global `io.emit` |
| `marker:deleted` | `{ id:<number> }` | global `io.emit` |

REST-side emitters (must be wired in Phase 4/5): `POST /location/prefs` (stopped), `/pause` (paused), `/stop` (stopped), `/update` (throttled map keyed by user with `retryAfterMs`; on success emits `location:updated`; error codes emit removals), marker create/update/delete, stale sweep.

### 2.5 Audience/privacy rules

`canView(viewer, _sharerRole, audience, selectedViewerIds)` — sharer role ignored:
- `all_authenticated`, `campus`, `students` → viewer role ∈ {student, teacher, admin}.
- `teachers` → viewer role ∈ {teacher, admin}.
- `selected` → `selectedViewerIds` contains `Number(viewer.id)`.
- `none`/unknown/no viewer → false.

`selected` leak prevention: recipients come from `location_audience_members` (DB), not the update payload; validated at save time (positive ints, ≤100, exists/active/approved/not self); recipient list cleared when sharing is turned off or audience changes; no `aud:selected` room exists. `location:snapshot` applies the same filter. **Known gap preserved from code:** `location:removed` is global, so a stop/pause reveals a `userId` to everyone (metadata leak, matches docs).

Two distinct throttles: per-socket closure (`sockets/index.js`, ack without `retryAfterMs`) and per-user `Map` (`locations/routes.js`, HTTP `{throttled, retryAfterMs}`). Resume publishes nothing; the next update publishes. Expiry max 1 day; 60 s staleness; stale sweep default 30 s; bcrypt hashes cost 12 (`$2b$`).

---

## 3. Every docs-vs-code disagreement (code wins)

| # | Docs say | Code does | Preserve |
|---|---|---|---|
| 1 | `API.md:45`: category PATCH updates `name/kind/icon/colour/sortOrder/isActive` | `categories/service.js:30-43` updates only `name`, `kind`, `is_active` | Code — ignore icon/colour/sortOrder |
| 2 | `API.md:46`: category DELETE soft-deletes and reassigns dependents | `categories/service.js:46-55` throws `409 CONFLICT` if referenced; `reassignTo` query ignored | Code — no reassignment |
| 3 | `API.md:19` features flags omit `publicMapPreview` | `server.js:104-112` adds `publicMapPreview:true` | Code |
| 4 | `API.md:11`: all failures use JSON envelope; `RATE_LIMITED (429)` | global `/api` limiter returns plain-text `429` with no envelope; only the two auth limiters use JSON `RATE_LIMITED` | Code |
| 5 | `API.md:8`: mutations require `X-Requested-With: fetch` (login not discussed) | `middleware/auth.js:25` intends to exempt login but compares `'/api/v1/auth/login'` while `req.path` is `'/v1/auth/login'` under `/api` mount — login effectively requires the header | Code (note in report) |
| 6 | (implicit) admin creates return 201 | `admin/routes.js:13-20` `send()` ignores `okStatus`; all are 200 | Code |
| 7 | `API.md:24`: register takes `studentId?` | `auth/service.js:55` `void studentId` — accepted, never stored | Code |
| 8 | `API.md:36`: campus create fields omit `aliases`; GET omit `includeInactive` | service consumes `aliases` and `includeInactive` | Code |
| 9 | `API.md:43`: categories GET only `kind`, active only | also `q` and `includeInactive` | Code |
| 10 | `API.md:51-52`: markers GET/POST omit `includeAliases` and `aliases` | both supported | Code |
| 11 | `API.md:63`: "server-throttled to 1 update/second" | HTTP returns **200** `{throttled:true, retryAfterMs}`; socket returns `{ok:true, throttled:true}` | Code |
| 12 | `API.md:79,88`: admin list envelopes omit `path` | `listMeta()` adds `path:'/users'` / `'/markers'` | Code |
| 13 | `SOCKET_CONTRACT.md:22`: `location:snapshot` payload `items[]` | emits a **bare array**; only `snapshot:request` ack wraps `items` | Code |
| 14 | `SOCKET_CONTRACT.md:24`: `location:removed` emitted for admin-disable/session invalidation | admin disable/reject deletes DB rows but emits nothing; `account_inactive` only on that user's next reconnect | Code — note as known gap; spec says REST disable must remove live point (DB) which code does |
| 15 | `SOCKET_CONTRACT.md:34`: per-update active/approved check | only checked at connect; later updates check prefs/expiry only | Code |
| 16 | `SOCKET_CONTRACT.md`: one 1/s throttle | two throttles (per-socket, per-user Map with `retryAfterMs`) | Code |
| 17 | `SOCKET_CONTRACT.md:33`: `location:status` failure shape not given | `{ok:false,error}` with no `code` | Code |
| 18 | `SOCKET_CONTRACT.md:44,46`: stale cutoff `<60s`, delete `>60s` | `isStale` uses strict `>` (60 s exactly still visible); sweep deletes `<=` | Code |
| 19 | `SOCKET_CONTRACT.md:16,25-27`: marker rooms for marker delivery | marker rooms joined but all marker emits are global | Code |
| 20 | `SOCKET_CONTRACT.md:15`: `admin` room | joined, never targeted; no `aud:admin` | Code |
| 21 | `GEOJSON.md:39`: `osmType` is `way` or `node` | seeder also accepts `relation` | Code |
| 22 | `GEOJSON.md:44`: source is `OpenStreetMap way/<id>` or `node/<id>` | seeder accepts any `OpenStreetMap ` prefix | Code |
| 23 | `GEOJSON.md:45`: `description` optional | seeder requires the key to exist | Code |
| 24 | `SCHEMA.md:47`: `boundary_geojson` is Polygon/MultiPolygon | stored geometry also includes 38 LineStrings and 7 Points | Code |
| 25 | `SCHEMA.md:111`: users 1─* campus_aliases via creator FK | `campus_aliases` has no user FK at all | Code |
| 26 | `SCHEMA.md:93-95`: `settings` seeded with defaults | table created but never read/written; only `map_settings` seeded | Code |
| 27 | `SCHEMA.md:4-5`: migration description omits virtual `0001_baseline` and seeding on every startup | `migrate.js` uses virtual baseline and calls `seed()` on every run | Code |
| 28 | README/KNOWN_LIMITATIONS/TASK_BOARD: **16 tests, 16/16** | `tests/run.js` has **17** tests; baseline `npm test` prints `17/17 passed` | Code — port 17 |
| 29 | KNOWN_LIMITATIONS: dashboard/profile/settings/live-location pages are minimal | server serves `map.html` for all four routes; Vercel rewrites likewise | Code — serve `map.html` |
| 30 | README/SPLIT_DEPLOYMENT present `BASE_URL` as client/socket origin | `config.baseUrl` is read but unused | Code — read for parity, don't use for socket URL |
| 31 | README/KNOWN_LIMITATIONS describe CSRF guard without exceptions | `NODE_ENV=test` bypasses; login exception is broken | Code |
| 32 | **Prompt Phase 1** says "fail fast if `SESSION_SECRET` is missing/weak in production, same as Node" | Node has a default `dev-insecure-secret-change-me` and no fail-fast | Open question — see §8 |
| 33 | `docs/API.md` does not mention unwired modules | `search`, `boundaries`, `users` modules exist but are never mounted | Code — don't port them as routes |

No disagreements were found for: health, `/config/public` core fields, auth register/login/logout/me semantics, CRUD paths and auth levels, all live-location endpoint names, all admin sub-routes and field names, `/audit`, map config/geojson/search, validation bounds, and audit-log redaction of `password|cookie|token|authorization|session|latitude|longitude|accuracy|coords` keys.

---

## 4. Crate choices, versions, and session design

### 4.1 Verified crate table (checked on crates.io / docs.rs 2026-12-14)

| Crate | Exact version | MSRV | Why |
|---|---|---|---|
| `axum` | 0.8.9 | 1.80 | HTTP router, Express equivalent |
| `tokio` | 1.54.2 | 1.85 | Async runtime; features `rt-multi-thread, macros, net, signal, fs` |
| `tower` | 0.5.3 | 1.64 | Layer/Service traits |
| `tower-http` | 0.7.1 | 1.65 | features `trace, cors, limit, fs, set-header, sensitive-headers` |
| `socketioxide` | 0.19.1 | **1.94** | Socket.IO v4/Engine.IO v4 server, Tower layer |
| `sqlx` | 0.9.1 | **1.94** | features `runtime-tokio, sqlite, time`; runtime queries only |
| `serde` | 1.0.230 | 1.71 | derive |
| `serde_json` | 1.0.157 | 1.71 | JSON + GeoJSON |
| `bcrypt` | 0.19.3 | — | verifies `$2b$` cost-12 Node hashes (crate's own Node-interop tests) |
| `dotenvy` | 0.15.7 | 1.56 | `.env` loading |
| `tower-sessions` | 0.15.0 | — | optional (see §4.3) |
| `tower-sessions-sqlx-store` | 0.16.0 | — | optional SQLite store for tower-sessions |
| `tower_governor` | 0.8.0 (last published 2025-08) | — | optional; prefer simple in-process limiter |

**Binding MSRV = 1.94.0.** Add `rust-toolchain.toml` pinning ≥1.94.0. `Cargo.lock` will be committed.

**Critical correction:** socketioxide 0.19.1 has **no `axum` feature flag**. `axum` is only a dev-dependency. Integration is via the plain Tower layer: `let (layer, io) = SocketIo::new_layer(); Router::new().layer(layer)`. Do **not** enable socketioxide's `v4` feature — that targets legacy Engine.IO v3 JS clients; the default protocol is v4 (JS client 3.x+), which matches the vendored 4.8.4 browser bundle. Use features `state` and `extensions` only.

bcrypt verification is safe: `bcrypt 0.19.3` accepts `2y/2b/2a/2x` prefixes, reads cost from the hash, uses the same 72-byte truncation as Node, and its test suite includes `can_verify_hash_generated_from_node`. Use `verify()` in `tokio::task::spawn_blocking`; do **not** use argon2 or `non_truncating_verify`.

### 4.2 Session decision (required by the prompt)

**Decision: hand-rolled session layer on sqlx, shared by HTTP and the Socket.IO handshake.** tower-sessions is intentionally NOT used for auth. Justification:

1. Existing `express-session` cookies will not be recognised either way (the user explicitly accepts one re-login). tower-sessions therefore buys no compatibility benefit — it would introduce a *third* cookie format and its own `sessions` table while still requiring a shim.
2. The riskiest integration point is the socket handshake. A hand-rolled layer gives one deterministic code path: read `Cookie: <SESSION_COOKIE_NAME>`, look up an opaque token in the same `SESSION_DB_PATH` SQLite file used by HTTP, check expiry, return `UNAUTHORIZED` on any failure. The same helper is called from the axum `from_fn` middleware and from the socketioxide connect middleware — no reliance on HTTP extension propagation through Engine.IO polling, and no `MaybeHttpExtension` extractor errors that merely log instead of producing a clean `connect_error`.
3. Fewer dependencies and no lazy-load/concurrency warnings on a 0.5-core budget.

The layer will preserve Node's cookie contract: name from `SESSION_COOKIE_NAME` (default `connect.sid`), `HttpOnly`, `SameSite`/`Secure`/`Domain` from env, `Max-Age` 8 hours, `Path=/`, session row in the separate `SESSION_DB_PATH` file. Login inserts a row and sets the cookie; logout deletes the row and clears the cookie; `/me` re-reads the user from `app.db` on every request (so disable/approval take effect immediately). **Existing express-session cookies are rejected; everyone logs in once after the switch — this will be stated in the final report.**

### 4.3 Proven handshake approach (on paper, verified API names)

- Shared state: `Arc<AppState>` with `db: SqlitePool`, `session_db: SqlitePool`, `config: Arc<Config>`, `io: SocketIo`. Put it in axum via `Router::with_state` (`State<Arc<AppState>>` extractors) and in socketioxide via `SocketIo::builder().with_state(Arc::clone(&state)).build_layer()` (feature `state`), using `socketioxide::extract::State<Arc<AppState>>` in handlers.
- Cookie read: inside a connect middleware, `socket.req_parts().headers.get(http::header::COOKIE)` → parse the named cookie → `sqlx::query_as` on `sessions` → `sqlx::query_as` on `users JOIN roles` → status check (`pending`/`rejected`/`disabled` → distinct `Display` error strings).
- Rejection: connect middlewares are chained with `io.ns("/", on_connect.with(auth_middleware))`. Returning `Err(AuthError("UNAUTHORIZED"))` (a type implementing `Display`) makes socketioxide send `connect_error` with that message — exactly matching Node's `next(new Error('UNAUTHORIZED'))`. Use `MaybeHttpExtension<...>` only if a future tower-sessions bridge is added.
- Attach user: `socket.extensions.insert(CurrentUser { id, role })` (feature `extensions`) so every event handler can extract it; join rooms in the connect handler **before the first `.await`** (socketioxide lifecycle rule).
- On rejection/DB failure: global `io.to(...)`/`io.emit` of `location:removed` with reason `account_inactive` (Node behaviour), then `socket.close_connection()`.
- Keep auth queries short; use `tokio::select! { lookup, socket.closed() }` so a disconnecting client doesn't hold a DB read.
- Layer order in axum (later layers wrap earlier ones): `.layer(socketio_layer).layer(cors_layer).layer(trace_layer).layer(middleware::from_fn(serve_socket_io_client)).layer(middleware::from_fn(load_user))` — the client-JS guard must be **outermost** (see §5).

### 4.4 Alternatives if a chosen crate misbehaves (honest fallbacks)

- If `socketioxide 0.19.1` handshake extraction fights us → keep it as the protocol server but do all auth with the hand-rolled cookie helper (already the decision).
- If `tower_governor 0.8.0` is incompatible with tower 0.5.3 → simple in-process `from_fn` token bucket keyed by IP, respecting `TRUST_PROXY` for `X-Forwarded-For`.
- If `sqlx 0.9.1` MSRV/toolchain is unavailable → downgrade to a version compatible with the installed Rust, re-verify, and report; never switch to compile-time `query!` macros.

---

## 5. Serving `/socket.io/socket.io.js`

Verified: **socketioxide does not serve the browser client bundle** (its service only delegates to `EngineIoService`). The Node `socket.io@4.8.4` package ships the standalone browser bundle at `node_modules/socket.io/client-dist/socket.io.js` (153,519 bytes) and `client-dist/socket.io.min.js` (47,295 bytes) — both present in this repo's `node_modules`. Package licence: **MIT**. This is the exact file Node serves at `/socket.io/socket.io.js`, so vendoring it guarantees protocol compatibility (`EIO=4`).

Plan:
1. Copy `socket.io.min.js` into `rust-backend/vendor/socket.io.min.js` and `include_bytes!` it into the binary (single-binary deploy, no runtime file dependency). Commit the MIT licence text in `rust-backend/vendor/LICENSE.socket.io.txt` and record the source package+version in the final report. **No frontend edit.**
2. Serve it at exactly `/socket.io/socket.io.js` with `Content-Type: application/javascript; charset=utf-8` and `Cache-Control: public, max-age=86400`.
3. **Route-shadowing trap:** `engineioxide 0.18.1`'s `is_req_path("/socket.io/socket.io.js", "/socket.io")` returns true, so the socket layer intercepts that URL and returns JSON 400 (`UnsupportedProtocolVersion`, no `EIO=`). A normal axum `.route()` under the layer will never be reached. Fix: an **outermost** `middleware::from_fn` guard that short-circuits that exact path before the socket layer (layer order per §4.3).
4. CORS must cover the script request and all `/socket.io/*` polling XHRs with `Access-Control-Allow-Credentials: true`; the guard runs before CORS so allowlisted origins still get headers (set them in the guard as needed, or place the CORS layer outside the guard — decide by smoke test).
5. Phase 1 smoke test: `curl -sS -D - http://<host>/socket.io/socket.io.js -o /tmp/s.js` must show JS bytes, `200`, not JSON 400.

---

## 6. Database plan

- Reuse the **same SQL files**: read `../src/db/schema.sql` as virtual `0001_baseline` and `../src/db/migrations/*.sql` from disk at runtime, or `include_str!` them from the same paths at compile time — **one source of truth, no hand-copied SQL**. (Prefer `include_str!` for single-binary deploy; both satisfy the rule.)
- Migration order (filename sort; verified): `0001_baseline` (virtual), `0002_admin_extensions.sql`, `0002_plan2_validation.sql`, `0003_email_normalized_unique.sql`, `0003_plan2_search_map.sql`, `0004_map_tiles.sql`, `0005_approval_selected_audience.sql`.
- Track names in `schema_migrations(name TEXT PRIMARY KEY, applied_at TEXT)` with `INSERT OR IGNORE` and ISO-8601 timestamps — exactly like `src/db/migrate.js`.
- Reproduce tolerant handling: `duplicate column name|already exists` (case-insensitive) → mark applied and continue; special case for `0002_plan2_validation` → if the main SQL fails with something else, try `ALTER TABLE campus_locations ADD COLUMN boundary_geojson TEXT`, ignoring `duplicate column name`, then mark applied; otherwise fail. Note `schema.sql` already declares `boundary_geojson`, so on a fresh DB the duplicate-column branch fires first.
- `seed()` runs on every startup (Node behaviour): `INSERT OR IGNORE` roles `admin/teacher/student`, categories `Academic`/`Administrative`/`Facility` (campus) and `General` (marker), and — only when both `ADMIN_BOOTSTRAP_EMAIL` and `ADMIN_BOOTSTRAP_PASSWORD` are set and that email is absent — bcrypt cost-12 admin `display_name='Administrator'` plus default `sharing_preferences(is_sharing=0, audience='none', expires_at=NULL)`.
- Campus seed subcommand `seed-campus`: load `../data/iiuc-campus.geojson`, `BEGIN IMMEDIATE`, `DELETE FROM campus_locations WHERE source LIKE 'OpenStreetMap %'`, ensure categories `Buildings`/`Roads & Paths`/`Campus Facilities`, insert all 183 features with the same anchor computation (Point / line midpoint with `cos(lat)` scaling / first-ring area-weighted centroid), `boundary_geojson = JSON.stringify(feature.geometry)`, `created_by` = first active admin, `is_verified=0`, `is_active=1`, then `COMMIT`/`ROLLBACK`. Idempotent; never touches manually added rows. Expected counts: **183 total = 123 buildings + 38 roads/paths + 22 facilities = 138 polygons + 38 lines + 7 points** (48 named, 135 unnamed; 176 ways + 7 nodes).
- Pool/pragmas: `SqlitePoolOptions::new().max_connections(1)` — SQLite allows one writer and the budget is 0.5 core; a single shared pool also avoids `SQLITE_BUSY` surprises. Execute `PRAGMA journal_mode=WAL`, `PRAGMA foreign_keys=ON`, `PRAGMA busy_timeout=5000` on connection setup (the latter two are per-connection, not stored in the file). Keep writes in short transactions; never hold a transaction across an `.await` on network/socket work.
- Both backends open the same `app.db`; sessions stay in the separate `sessions.db`. WAL sidecars (`-wal`, `-shm`) must be backed up together; run only one backend at a time (and only one migrator). No backend-specific metadata exists in the DB, so rollback is just pointing traffic back to Node.
- `check-resources` subcommand optional; if added, mirror `scripts/check-resources.js` (snapshot sizes of `app.db`, `app.db-wal`, `sessions.db`).

---

## 7. Parity-test plan (Phase 6)

Target **17** Rust integration tests (not 16 — see §0/§3). Each uses a temp SQLite DB, real HTTP requests against the axum app, seeded admin/teacher/student (bcrypt cost 10 like `seedUser()`), `connect.sid` cookie replay, and `X-Requested-With: fetch`.

| # | Node test name | Rust parity test |
|---|---|---|
| 1 | health endpoint works | GET health → 200 + `ok:true` |
| 2 | public config exposes compliant tile providers and Referer policy | GET config/public; assert `Referrer-Policy` header, ≥2 providers, `osm-standard` URL/attribution, no `{s}` |
| 3 | map explorer: config, GeoJSON, and search endpoints are public | GET map/config, map/geojson (≥150 features, counts.buildings>0, heightMode `estimated`), map/search?q=library, GET /map3d |
| 4 | auth login success and /me | login → cookie → /me role |
| 5 | auth invalid credentials rejected | wrong password → 401 |
| 6 | authorization: non-admin cannot access admin stats | student → /admin/stats → 403 |
| 7 | admin can access stats and user list | admin → stats/users → 200 |
| 8 | campus/map data: admin creates campus location and authenticated list returns it | admin POST campus + GET list |
| 9 | markers: authenticated user can create; owner can update | student POST marker + PATCH own marker |
| 10 | GPS/location: update requires sharing enabled and validates coords | bad coords → 400/403; prefs → 200; valid update → 200; stop → 200 |
| 11 | privacy: viewer audience filtering hides non-authorized live locations | service-level `listVisible` with `teachers` audience: student hidden, teacher visible |
| 12 | socket contract: handlers register expected events (mock) | real Socket.IO client test registering all 8 client→server handlers (or documented manual script if real client unavailable) |
| 13 | admin: disabling user removes live location (privacy/safety) | admin PATCH user isActive=false → live row gone |
| 14 | registration: pending until an admin approves, then login succeeds | register → pending login 403 `REGISTRATION_PENDING` → admin approve → login 200 |
| 15 | selected audience: only explicitly named viewers can see the point | prefs `selected` → update → listVisible allowed/other + fake/real `io.to` rooms exactly `[user:<allowedId>]` |
| 16 | pause/resume: point is removed on pause and restored on resume | prefs/update/pause/resume with live-row assertions |
| 17 | stale sweep: points older than 60s are removed and reported | service-level `sweepStale()` with 120 s-old row → reported + deleted |

Additional Phase 6 work:
- Contract-comparison script boots Node and Rust on different ports against two fresh seeded DBs, runs the same request sequence (health, public config, map APIs, register, pending login, approve, login, me, campus CRUD, markers, prefs/update/visible, admin stats/users, error cases), and diffs status codes + JSON bodies, ignoring only ids, timestamps, cookies and Node's unordered fields. **Fix Rust; never edit Node to match Rust.**
- Frontend smoke checklist with honest labels (verified-by-me vs needs-my-browser-check): login, register, `/map` + 183 features + tiles, search, marker create, share between two accounts, selected-audience picker, `/map3d` search/detail, admin approval, admin pages.
- Verification commands: `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`, `npm test`, `npm run lint`, contract-comparison script.

---

## 8. Risks and open questions for the maintainer

1. **Rust is not installed.** `cargo --version` fails on this machine. Install rustup + MSVC build tools before Phase 1; pin toolchain ≥1.94.0.
2. **`SESSION_SECRET` fail-fast.** The prompt asks for fail-fast on a missing/weak secret "same as Node", but Node has a default `dev-insecure-secret-change-me` and no validation. I will preserve the default and emit a clear warning in production; **confirm whether to hard-fail instead.**
3. **CSRF login exemption.** Node intends to exempt login but the broken path comparison means the header is required in production. Preserve the broken behaviour (code wins) or fix it in both backends? Need a decision — default is preserve.
4. **Plain-text global 429.** Node's 300/min limiter returns a plain-text body with no `RATE_LIMITED` code, contradicting the uniform envelope. Preserve exactly (default) or normalise? Default: preserve.
5. **`location:removed` is global** even for `selected` sharers (metadata leak). Privacy rule 5 says stop if unsure about leaks — this is the code's intended behaviour and is documented; I will preserve it and flag it, but confirm it is acceptable before Phase 5.
6. **Admin-disable emits no socket removal** (DB row is deleted; clients learn on their next reconnect via `account_inactive`). Phase 4 prompt asks for immediate removal on disable — DB removal is immediate, socket event is not. Confirm whether to add an event (a deliberate fix) or preserve code.
7. **Test count is 17, not 16.** Confirm the parity suite targets 17.
8. **`include_str!` vs runtime file reads** for schema/migrations/GeoJSON. I prefer `include_str!` (single binary) — confirm that reading the same source files at compile time satisfies "same source of truth" for your deployment.
9. **Vendored socket.io client licence** (MIT) must be committed in `rust-backend/vendor/`; confirm that is acceptable (no frontend change).
10. **Vercel/Pages** remain static; only the API host changes. No live backend is currently verified — no live deployment testing is possible here.
11. **No browser/device-GPS tests** are possible in this environment; frontend items will be labelled `needs-my-browser-check` rather than claimed as verified.
12. **Rate-limit headers** will be `RateLimit-Limit`, `RateLimit-Remaining`, `RateLimit-Reset`, `RateLimit-Policy` (draft-6 style, as in express-rate-limit 7.5.1); no `X-RateLimit-*`. Note any deviation in the Phase 3 report.
13. **Morgan** is never used in Node; adding `TraceLayer` access logs is a deliberate improvement — confirm acceptable.

---

## Appendix — verified crate pin block (Phase 1 starting point)

```toml
[package]
name = "iiuc-map-server"
version = "0.1.0"
edition = "2021"

[dependencies]
axum = "0.8.9"
tokio = { version = "1.54.2", features = ["rt-multi-thread", "macros", "net", "signal", "fs"] }
tower = "0.5.3"
tower-http = { version = "0.7.1", features = ["trace", "cors", "limit", "fs", "set-header", "sensitive-headers"] }
socketioxide = { version = "0.19.1", features = ["state", "extensions"] }
sqlx = { version = "0.9.1", features = ["runtime-tokio", "sqlite", "time"] }
serde = { version = "1.0.230", features = ["derive"] }
serde_json = "1.0.157"
bcrypt = "0.19.3"
dotenvy = "0.15.7"
anyhow = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
# optional, only after compile check:
# tower_governor = "0.8.0"
```

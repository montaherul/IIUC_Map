# Known Limitations

Current implementation status: functional course/demo system with the full
Montaherul lead/integration scope implemented. Remaining items are explicitly
out of scope for the frozen contract or require external human action.

## Resolved in this integration pass
- Registration now creates a **pending, inactive** account. Admin approval is
  required before login, and pending/rejected accounts are refused with specific
  error codes. (Previously self-registration activated accounts immediately.)
- `selected` audience is implemented end to end: recipient persistence,
  validation, delivery only to `user:<id>` rooms, and clearing on stop/switch.
- Pause/resume is implemented over both REST and Socket.IO, with the live point
  removed on pause and republished on the next GPS update after resume.
- Stale live points are swept server-side (60s cutoff) and removal is broadcast.
- Legacy `backend/` scaffold removed; runtime is standardized on `src/`.
- Unused `better-sqlite3` dependency removed.
- Split deployment client support added (`public/js/config.js`, meta override,
  cross-origin credentials, runtime socket URL).

## Product / PLAN2 gaps (intentionally out of scope)
- Advanced admin map picker, boundary GeoJSON editor, bulk import/export,
  reports/notifications, QR deep links, and emergency modules are not built.
- Dashboard/profile/settings/live-location pages are minimal; the map page is
  the primary authenticated experience.
- Public visitor preview is read-only campus data only; it never exposes GPS.

## Security / operations
- CSRF protection is the `X-Requested-With` header guard plus session cookies;
  a production deployment should add a token-based CSRF layer and a strict CSP.
- Audit coverage spans login/admin/user/campus/marker/category/settings and
  location lookups, but not literally every read event.
- SQLite is suitable for a course deployment and modest traffic, not
  high-concurrency production. Migrations are forward-only; take a backup before
  deploying a release that adds one.
- Rate limits use in-process memory; multiple API instances would need a shared
  store.

## Data / realtime
- One latest live point per user (latest-only is intentional; no movement
  history).
- GPS updates are server-throttled to ~1/second; queued offline replay is
  intentionally not implemented.
- Socket reconnect relies on session state; clients refetch visible points on
  reconnect.

## Testing / evidence
- `tests/run.js` covers API/service/socket-contract behavior in an isolated temp
  database (16 tests). It is not a browser/device-GPS/network-capture suite.
- Browser permission UX, Leaflet rendering, mobile behavior, packet captures,
  and deployment/network diagrams are manual/external deliverables; templates
  and checklists are provided in `docs/DEMO_SCRIPT.md` and
  `docs/RESOURCE_EVIDENCE.md`.
- A real Vercel deploy, a live server, remote branch pushes, PR review history,
  and the final demo rehearsal require credentials and human action.

## Base map / tiles
- The default `osm-standard` tile server (`tile.openstreetmap.org`) is
  best-effort interactive use only and can return HTTP 403 if the Referer is
  missing/blocked or the client is rate-limited/blocked. The app mitigates this
  with `Referrer-Policy: strict-origin-when-cross-origin`, a provider registry,
  per-provider attribution, an error threshold, an offline canvas fallback, and
  a manual retry button.
- `osm-de` is a second policy-compliant choice. OSM France is excluded because
  its policy requires public/no-login access, which conflicts with this
  role-gated app.
- For real production traffic, configure a dedicated commercial or
  institution-hosted tile service via `TILE_PROVIDER`/`TILE_URL_TEMPLATE`/
  `TILE_PROVIDERS_JSON`. Do not point production traffic at volunteer OSM
  servers.
- Tiles are never bulk-downloaded, prefetched, or cached beyond normal browser
  behavior; attribution is always visible.

## Backend/deployment decisions (2026-12-15, `montaherul`)

- **Static hosting (Vercel/GitHub Pages) cannot guard pages or serve the API —
  accepted, by design.** Static hosts have no server code, so there are no
  server-side page guards, no `/api/*`, and no Socket.IO there. Admin HTML
  files are still served as static shells, but every API they call is
  authenticated/role-checked by the real backend, so no data is exposed.
  Supported deployments are: (a) single-server — the Rust binary (or Node)
  serves frontend + API + sockets from one origin (recommended), or
  (b) split — static frontend on Vercel/Pages pointing at an external
  backend via `public/js/config.js` / `iiuc-api-base` meta
  (see `docs/SPLIT_DEPLOYMENT.md`). Do not treat a static-only deployment as
  a complete app.
- **Node and Rust sessions are intentionally incompatible — accepted.**
  Node uses signed `express-session` cookies over a `connect-sqlite3`
  `sessions` table; Rust uses random unsigned tokens in its own
  `rust_sessions` table (same `sessions.db`, no schema clash). Cookies are
  not interchangeable, so switching backends requires one fresh login.
  Passwords (bcrypt hashes in the shared `users` table) carry over.
  Implementing cross-backend session interop was rejected: high complexity
  and security surface for a one-time re-login. Pick one backend per
  deployment and run only one at a time against a given database.
- **Rust compiler warnings: resolved.** `cargo check` is now warning-free
  (unused imports removed via `cargo fix`, a duplicated `#[path]` module
  include of `services/locations.rs` collapsed to a single import, and a
  few parity/dead-code items annotated with targeted `#[allow(dead_code)]`
  instead of being deleted). `cargo clippy` was not run as a gate.

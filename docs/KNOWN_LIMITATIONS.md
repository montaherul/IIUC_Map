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

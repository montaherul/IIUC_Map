# IIUC Live Campus Map

Live campus map for CSE-3634 (Team 3): Leaflet/MapLibre campus maps, opt-in live location sharing with audience privacy, markers, and admin management. Backends: **Rust** (`rust-backend/`, canonical) or Node.js/Express (`src/server.js`, reference) — same API, same SQLite database. Frontend is vanilla HTML/CSS/JS in `public/`.

## Setup (clone → run, no manual port/API-URL changes)

**Assigned ports (Team 3): Client `3003` · Server `4003`** — preconfigured in `.env.example` and `public/js/config.js`; please don't change them for submission testing.

### 1. Required software

- **Node.js 18+** (tested with Node 24) + npm — client server and Node backend option.
- **Rust stable** (rustup) — only for the Rust backend: <https://rustup.rs>.
- No separate database installation: SQLite files are auto-created in `data/`.

### 2. Install

```powershell
git clone https://github.com/montaherul/IIUC_Map.git
cd IIUC_Map
npm install          # only needed for the Node backend option; client needs no deps
Copy-Item .env.example .env   # macOS/Linux: cp .env.example .env
```

### 3. Environment variables

Edit `.env` before first run. At minimum set a strong `SESSION_SECRET` (`openssl rand -hex 32`). `ADMIN_BOOTSTRAP_EMAIL` / `ADMIN_BOOTSTRAP_PASSWORD` create an admin on first migrate if that email does not exist; change/remove after bootstrap.

`.env.example` keys (defaults already match the assigned ports):

| Variable | Purpose | Default/example |
|---|---|---|
| `NODE_ENV` | `development`/`production`/`test` | `development` |
| `PORT`, `HOST` | Server bind (Team 3 server port) | `4003`, `127.0.0.1` |
| `BASE_URL`, `CORS_ORIGIN`/`CORS_ORIGINS` | Server URL / client origin(s) allowed | `http://localhost:4003` / `http://localhost:3003` |
| `SESSION_SECRET` | Session signing secret (required for real use) | replace |
| `DATABASE_PATH` | SQLite DB path (relative to repo root) | `./data/app.db` |
| `SESSION_DB_PATH` | Session SQLite path | `./data/sessions.db` |
| `COOKIE_SAMESITE`, `COOKIE_SECURE`, `COOKIE_DOMAIN` | Cross-site session cookie controls | `lax`, auto, unset |
| `SESSION_COOKIE_NAME` | Session cookie name | `connect.sid` |
| `TRUST_PROXY` | Enable when behind TLS proxy | `0` |
| `APP_NAME` | Public app name | `IIUC Live Campus Map` |
| `REGISTRATION_ENABLED` | `1` allows `/register` and register API | `1` |
| `STALE_SWEEP_MS` | Live-point stale sweep interval | `30000` |
| `ADMIN_BOOTSTRAP_EMAIL/PASSWORD` | One-time bootstrap admin | local only |
| `TILE_PROVIDER`, `TILE_ERROR_THRESHOLD`, `TILE_*` | Base-map provider and overrides | see `docs/MAP_TILES.md` |

### 4. Database setup (SQLite, automatic)

```powershell
# Rust backend (run from repo root so .env is loaded):
cargo run --manifest-path rust-backend/Cargo.toml -- migrate
cargo run --manifest-path rust-backend/Cargo.toml -- seed-campus
# Node backend alternative:
npm run migrate
npm run seed:campus
```

This creates `data/app.db` + `data/sessions.db`, applies the schema, seeds roles/categories/bootstrap admin, and loads the 183 campus features. (Migrations also run automatically when a server starts; `seed-campus` is needed once.)

### 5. Run the client (frontend, port 3003)

```powershell
npm run client
```

Open **http://localhost:3003** — the frontend is preconfigured to call the API at `http://localhost:4003` (see `public/js/config.js`); no further configuration needed.

### 6. Run the server (backend, port 4003) — pick one, in a second terminal

Rust (canonical):

```powershell
cargo run --manifest-path rust-backend/Cargo.toml
```

Node alternative:

```powershell
npm start
# or with auto-reload: npm run dev
```

Single-server shortcut: opening http://localhost:4003 directly also works (the backend serves the same frontend same-origin).

**Docker (one command, full stack):** with Docker installed, `docker compose up --build -d` builds and runs everything (frontend + Rust backend + SQLite volume) on http://localhost:4003 — see `docs/DOCKER.md`.

## Run (legacy single-port, Node)

```powershell
npm run migrate
npm start
```

Open `http://localhost:4003` (the `.env` `PORT`).

Pages:
- `/` landing
- `/map` existing Leaflet campus map (live location, markers)
- `/map3d` (also `/explore`) MapLibre 2D/3D campus explorer (public GeoJSON footprints, search, layer controls)

## Campus data (OpenStreetMap)

The map is populated with real IIUC buildings, roads/paths, and campus facilities from
OpenStreetMap (ODbL), not scraped from Google Maps. The snapshot is committed as
`data/iiuc-campus.geojson`; seed it after migrating:

```powershell
npm run seed:campus
```

The seed is idempotent and only replaces rows whose `source` starts with `OpenStreetMap`.
Source, licence, filters, and limitations are documented in
`data/IIUC_CAMPUS_PROVENANCE.md`. Rebuild the GeoJSON from an OSM XML extract with
`node scripts/build-iiuc-campus-geojson.js <extract.osm>`.

Useful scripts:

- `npm run lint` — syntax checks (`node --check`) on key server/test files.
- `npm test` — Node test harness (`tests/run.js`) using an isolated temp SQLite DB/session store (16 tests).
- `npm run check:resources` — read-only resource/config/database snapshot for evidence (`docs/RESOURCE_EVIDENCE.md`).
- `npm run check` — syntax check + tests.

## Authentication and API usage

- Session auth uses HTTP-only cookie (`connect.sid` by default).
- Self-registration creates a **pending** account. An administrator must approve it before login succeeds; pending and rejected accounts cannot start a session.
- Mutating API requests require header `X-Requested-With: fetch` (CSRF guard) and `Content-Type: application/json` for JSON bodies.
- Rate limiting is applied to `/api` and stricter limits to login/register.
- All API responses use `{ ok: true, data }` or `{ ok: false, error: { code, message } }`.

## Core API summary

See `docs/API.md` for details.

- Auth: `POST /api/v1/auth/register`, `POST /api/v1/auth/login`, `POST /api/v1/auth/logout`, `GET /api/v1/auth/me`
- Public config: `GET /api/v1/config/public`
- Health: `GET /api/v1/health`
- Map explorer (public): `GET /api/v1/map/config`, `GET /api/v1/map/geojson`, `GET /api/v1/map/search?q=`
- Campus/map (auth): `GET/POST/PATCH/DELETE /api/v1/campus`
- Categories (auth; admin manage): `GET/POST /api/v1/categories`
- Markers (auth; owner/admin modify): `GET/POST/PATCH/DELETE /api/v1/markers`
- Live location (auth): `GET/POST /api/v1/location/prefs`, `GET /api/v1/location/status`, `GET /api/v1/location/audience-candidates`, `POST /api/v1/location/update`, `POST /api/v1/location/pause`, `POST /api/v1/location/resume`, `POST /api/v1/location/stop`, `GET /api/v1/location/visible`
- Admin (admin role): `GET /api/v1/admin/stats|users|campus|markers|categories|locations|settings|system-health|audit`, `PATCH /api/v1/admin/users/:id`, approval routes, campus/category/marker CRUD
- Audit (admin): `GET /api/v1/audit`

## Deployment

Same-origin local use is the default. For the split deployment (static pages on Vercel, API/socket/SQLite on a Node host) see `docs/DEPLOYMENT.md` and `docs/SPLIT_DEPLOYMENT.md`. Client runtime API configuration lives in `public/js/config.js` and the `<meta name="iiuc-api-base">` tags in `public/pages/*.html`.

## Socket contract

See `docs/SOCKET_CONTRACT.md`. Socket.IO uses the session cookie; unauthenticated sockets are rejected. Events include snapshots and `location:updated`/`location:removed` with audience-filtered delivery.

## Documentation index

- API contract: `docs/API.md`
- Socket contract: `docs/SOCKET_CONTRACT.md`
- Database schema and migrations: `docs/SCHEMA.md`
- Campus GeoJSON contract: `docs/GEOJSON.md`
- Base map tiles and provider policy: `docs/MAP_TILES.md`
- Local/server deployment runbook: `docs/DEPLOYMENT.md`
- Split deployment (Vercel + Node API): `docs/SPLIT_DEPLOYMENT.md`
- Branch and merge rules: `docs/BRANCH_RULES.md`
- Task board: `docs/TASK_BOARD.md`
- Integration report: `docs/INTEGRATION_REPORT.md`
- Demo script: `docs/DEMO_SCRIPT.md`
- Resource/test evidence: `docs/RESOURCE_EVIDENCE.md`
- Lead work plan: `docs/MONTAHERUL_WORK_PLAN.md`

## Privacy and limitations

- Privacy policy: `docs/PRIVACY_POLICY.md`
- Known limitations: `docs/KNOWN_LIMITATIONS.md`

## Notes

- The active implementation is under `src/` and `public/`. The legacy `backend/` scaffold has been removed.
- Do not commit `.env`, SQLite DBs, or secrets.

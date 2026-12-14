# IIUC Live Campus Map — Rust backend (WIP)

This folder contains the in-progress Rust replacement for the Node backend in `src/`.
Status (2026-12-14): **compiles after fixes, not parity-verified**. Node remains the runnable reference backend.

## Prerequisites
- Rust toolchain >= 1.94 (see `rust-toolchain.toml`; project was built with stable 1.100.1).
- Windows: MSVC build tools (recommended) or a working MinGW-w64 GCC on `PATH` (SQLite is built via the `sqlite` feature).
- The repo's existing `public/`, `data/iiuc-campus.geojson`, `src/db/schema.sql`, and `src/db/migrations/*.sql` must remain in place (the Rust backend reads/embeds them).

## Build / run
From `rust-backend/` (PowerShell):

```powershell
# optional: load .env from repo root
Copy-Item ..\.env.example ..\.env  # then edit

cargo build
cargo run -- migrate        # apply migrations + seed roles/categories/bootstrap admin
cargo run -- seed-campus    # load ../data/iiuc-campus.geojson (183 features)
cargo run                   # start server on HOST:PORT (default 127.0.0.1:3000)
```

The server serves the existing frontend from `../public` and exposes the same `/api/v1/*` contract.

## Environment variables
Same names/defaults as `../.env.example` (`PORT`, `HOST`, `BASE_URL`, `APP_NAME`, `SESSION_SECRET`,
`DATABASE_PATH`, `SESSION_DB_PATH`, `TRUST_PROXY`, `CORS_ORIGIN`/`CORS_ORIGINS`, `COOKIE_SAMESITE`,
`COOKIE_SECURE`, `COOKIE_DOMAIN`, `SESSION_COOKIE_NAME`, `STALE_SWEEP_MS`, `REGISTRATION_ENABLED`,
`ADMIN_BOOTSTRAP_EMAIL`, `ADMIN_BOOTSTRAP_PASSWORD`, `TILE_PROVIDER`, `TILE_ERROR_THRESHOLD`,
`TILE_*`, and `NODE_ENV`). `NODE_ENV=test` is not used by Rust tests (no Rust parity suite yet).

## What is intentionally the same
- Routes, JSON envelope, error codes, session cookie name/flags, Socket.IO event names/rooms/acks.
- SQLite schema files and `schema_migrations` tracking (same SQL source files).
- bcrypt password hashes ($2b$, cost 10/12) verified with the `bcrypt` crate.
- OSM tile config/referrer policy and `/socket.io/socket.io.js` served (vendored `socket.io@4.8.4` client, MIT).

## Known differences / not finished
- **Not parity-verified.** No Rust port of the 17 Node tests and no contract-diff script yet.
- Existing express-session cookies are not reused; users must log in again after switching backends.
- Global `/api` rate limit keeps Node's plain-text 429 body; auth limiters return the JSON `RATE_LIMITED` envelope.
- Admin disable removes the live DB row immediately but does not emit a socket `location:removed` (matches Node).
- `cargo clippy -- -D warnings` / `cargo fmt --check` not yet cleaned.
- See `../docs/RUST_CONVERSION_PLAN.md` for the full contract inventory and 33 doc/code disagreements.

## Rollback
Point the API host / frontend `iiuc-api-base` back to the Node server. Both backends use the same
SQLite schema/data file; run only one backend at a time. Users will need to log in again after a switch.
# Deployment Guide (Node API + SQLite)

This is the operational runbook for the API/socket/SQLite host. The static
pages can be served by the same Express process (default) or by Vercel in a
split deployment (`docs/SPLIT_DEPLOYMENT.md`).

## 1. Server prerequisites

- Linux host (Ubuntu 22.04 LTS or similar) with a public hostname.
- Node.js 18+ (20/24 recommended) and npm.
- Nginx (or another TLS-terminating reverse proxy) and a TLS certificate.
- A non-root service user, for example `iiucmap`.
- Writable directory for SQLite files (`./data`).

## 2. Install

```bash
sudo useradd --system --create-home --shell /usr/sbin/nologin iiucmap
sudo mkdir -p /srv/iiuc-map
sudo chown -R iiucmap:iiucmap /srv/iiuc-map
sudo -u iiucmap git clone https://github.com/montaherul/IIUC_Map.git /srv/iiuc-map/repo
cd /srv/iiuc-map/repo
sudo -u iiucmap npm ci --omit=dev
sudo -u iiucmap cp .env.production.example .env
sudo -u iiucmap chmod 600 .env
```

Edit `.env` and replace every placeholder. At minimum:

- `SESSION_SECRET` — long random value (`openssl rand -hex 48`).
- `BASE_URL` — public HTTPS URL of the API.
- `CORS_ORIGIN`/`CORS_ORIGINS` — exact static-site origin(s).
- `COOKIE_SAMESITE=none`, `COOKIE_SECURE=1` for a cross-site static frontend.
- `TRUST_PROXY=1` behind Nginx.
- Bootstrap admin credentials for the first migration, then clear them.

## 3. Database and campus data

```bash
sudo -u iiucmap npm run migrate
sudo -u iiucmap npm run seed:campus   # optional first-time campus GeoJSON seed
sudo -u iiucmap npm run check:resources
```

`npm run migrate` is idempotent and applies `src/db/migrations/*` in order. The
bootstrap admin is created only when the configured email does not exist.

## 4. systemd service

```bash
sudo cp deploy/iiuc-map.service /etc/systemd/system/iiuc-map.service
sudo systemctl daemon-reload
sudo systemctl enable --now iiuc-map
sudo systemctl status iiuc-map
sudo journalctl -u iiuc-map -f
```

The unit restricts the service to `/srv/iiuc-map/repo/data`. Update
`ReadWritePaths` if `DATABASE_PATH`/`SESSION_DB_PATH` point elsewhere.

## 5. Nginx reverse proxy

```bash
sudo cp deploy/nginx.conf /etc/nginx/sites-available/iiuc-map.conf
# edit server_name and certificate paths
sudo ln -s /etc/nginx/sites-available/iiuc-map.conf /etc/nginx/sites-enabled/
sudo nginx -t && sudo systemctl reload nginx
```

The Nginx config forwards `/socket.io/` with WebSocket upgrade headers and sets
`X-Forwarded-Proto`. Keep `TRUST_PROXY=1` so secure cookies and client IPs are
correct.

## 6. Verify

```bash
curl -fsS https://api.example.com/api/v1/health
curl -fsS https://api.example.com/api/v1/config/public | head
npm run check:resources
```

Expected: `health` returns `{ "ok": true }`; `config/public` lists the tile
providers and `referrerPolicy: "strict-origin-when-cross-origin"`.

Manual smoke test:

1. Register a student → success message says approval is pending.
2. Try to log in → refused with `REGISTRATION_PENDING`.
3. Admin approves at `/admin/users` → student can log in.
4. Map loads tiles with visible OSM attribution and 183 campus features.
5. Start sharing with `selected` audience; only the named users see the point.
6. Pause → point disappears everywhere; resume → next GPS update reappears.
7. Stop sharing or wait 60 seconds → point is removed on all clients.

## 7. Backups and restore

SQLite runs in WAL mode. Back up the database and session store together while
the service is stopped, or use SQLite's online backup:

```bash
sudo systemctl stop iiuc-map
sudo -u iiucmap cp data/app.db data/app.db.$(date +%F).bak
sudo -u iiucmap cp data/sessions.db data/sessions.db.$(date +%F).bak
sudo systemctl start iiuc-map
```

Restore by stopping the service, replacing the files, and starting it again.
Test a restore on a staging copy before relying on it.

## 8. Rollback

```bash
cd /srv/iiuc-map/repo
sudo -u iiucmap git fetch --all
sudo -u iiucmap git checkout <previous-good-commit>
sudo -u iiucmap npm ci --omit=dev
sudo systemctl restart iiuc-map
```

Migrations are forward-only. Take a database backup before deploying a release
that adds a migration.

## 9. Resource evidence

`npm run check:resources` prints JSON with Node/platform, RSS/heap, database
and WAL sizes, session DB size, CORS/cookie config, stale sweep interval, tile
provider, and row counts. Paste the output and the output of
`/api/v1/admin/system-health` into `docs/RESOURCE_EVIDENCE.md`.

## 10. Security checklist

- [ ] HTTPS only; HTTP redirects to HTTPS.
- [ ] `SESSION_SECRET` is random and not committed.
- [ ] `.env` is `0600` and owned by `iiucmap`.
- [ ] Bootstrap admin password changed/removed after first login.
- [ ] `CORS_ORIGINS` is an explicit allowlist, never `*`.
- [ ] `COOKIE_SAMESITE=none` only with `COOKIE_SECURE=1` and HTTPS.
- [ ] Firewall exposes only 80/443; Node binds to localhost.
- [ ] SQLite files are not world-readable.
- [ ] Logs do not contain passwords, cookies, tokens, or coordinates.
- [ ] Tile provider policy and attribution reviewed.

# Deploying the Rust backend (production)

Step-by-step guide to run the Rust server (`rust-backend/`) on a small VPS and
connect the GitHub Pages frontend (e.g. `https://montaherulislam.me/IIUC_Map/...`)
to it. The frontend stays on GitHub Pages; only the API + Socket.IO + SQLite
move to your server.

```
Browser ──► GitHub Pages (static frontend, montaherulislam.me)
        └──► https://api.montaherulislam.me ──► Caddy/Nginx (HTTPS)
                                                  └─► Rust binary (127.0.0.1:3000)
                                                      └─► SQLite data/app.db
```

GitHub Pages cannot run a database or any server code — that is why the
deployed site currently 404s on `/api/v1/campus`, `/api/v1/markers`, login,
etc. This guide fixes that by hosting the backend properly. **SQLite is fine**
for this app (single process, WAL); you do not need PostgreSQL unless you later
move to serverless/multi-instance hosting (see `docs/KNOWN_LIMITATIONS.md`).

## 1. Prerequisites

- A VPS: Ubuntu 24.04, **2 GB RAM** recommended (the release build needs
  headroom; on 1 GB add swap, see Troubleshooting). Smallest plans are enough
  (Hetzner CX22 ≈ €4.50/mo, DigitalOcean $6/mo, Contabo similar).
- A hostname for the API, e.g. `api.montaherulislam.me`, with a DNS **A record**
  pointing at the VPS IP. Create it before step 6 (HTTPS issuance needs it).
- SSH access with `sudo`.

## 2. Install toolchain and clone

```bash
sudo apt update && sudo apt install -y git build-essential pkg-config libssl-dev curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # press Enter for defaults
source ~/.cargo/env
cargo --version

sudo useradd --system --create-home --shell /usr/sbin/nologin iiucmap
sudo mkdir -p /srv/iiuc-map
sudo git clone https://github.com/montaherul/IIUC_Map.git /srv/iiuc-map/repo
sudo chown -R iiucmap:iiucmap /srv/iiuc-map/repo
```

Build **on the server** (not on your PC): the binary embeds repo-relative
paths (`src/db/schema.sql`, migrations, `public/`, `data/`) from build time, so
it must be built where it will run, and the repo layout must stay intact.

```bash
cd /srv/iiuc-map/repo/rust-backend
cargo build --release     # first build takes several minutes
ls -lh target/release/iiuc-map-server
```

## 3. Configure `.env`

Create `/srv/iiuc-map/repo/.env` (never commit it):

```ini
NODE_ENV=production
HOST=127.0.0.1
PORT=3000
BASE_URL=https://api.montaherulislam.me
APP_NAME=IIUC Live Campus Map
SESSION_SECRET=<openssl rand -hex 32>
DATABASE_PATH=/srv/iiuc-map/repo/data/app.db
SESSION_DB_PATH=/srv/iiuc-map/repo/data/sessions.db
TRUST_PROXY=1
CORS_ORIGIN=https://montaherulislam.me
COOKIE_SECURE=true
REGISTRATION_ENABLED=1
TILE_PROVIDER=osm-standard
TILE_ERROR_THRESHOLD=6
ADMIN_BOOTSTRAP_EMAIL=you@example.com
ADMIN_BOOTSTRAP_PASSWORD=<strong password, change after first login>
```

Notes:

- `HOST=127.0.0.1` — only the reverse proxy (step 5) talks to the app.
- `CORS_ORIGIN` = the **frontend origin** (GitHub Pages custom domain). If you
  also serve the frontend from `montaherul.github.io`, add it comma-separated
  via `CORS_ORIGINS` instead.
- Cookies: `api.` and the apex domain are same-site, so the defaults
  (`SameSite=Lax`, `Secure` via `COOKIE_SECURE=true`) work for login sessions.
- The bootstrap admin is created by migrations when `.env` is present on first
  run. There is no self-service password-change API — keep this password safe
  (admins can reset other users from Admin → Users).
- `chmod 600 .env` and keep ownership with the service user (step 2).

## 4. Seed campus data + run as a service

```bash
cd /srv/iiuc-map/repo
sudo -u iiucmap rust-backend/target/release/iiuc-map-server seed-campus
# expect: loaded 183 features ... inserted 183 rows (building=123, road=38, poi=22)
```

Install the provided systemd unit (Rust version of `deploy/iiuc-map.service`):

```bash
sudo cp /srv/iiuc-map/repo/deploy/iiuc-map-rust.service /etc/systemd/system/iiuc-map.service
sudo systemctl daemon-reload
sudo systemctl enable --now iiuc-map
sudo journalctl -u iiuc-map -f        # Ctrl-C to stop following logs
curl -s http://127.0.0.1:3000/api/v1/health
```

Migrations run automatically on every startup; `seed-campus` is only needed
once (or when `data/iiuc-campus.geojson` changes).

## 5. HTTPS reverse proxy

**Option A — Caddy (recommended, automatic certificates):**

```bash
sudo apt install -y caddy
echo "api.montaherulislam.me { reverse_proxy 127.0.0.1:3000 }" | sudo tee /etc/caddy/Caddyfile
sudo systemctl reload caddy
curl -s https://api.montaherulislam.me/api/v1/health
```

Caddy handles WebSocket upgrades for Socket.IO automatically.

**Option B — Nginx + Certbot:** use `deploy/nginx.conf` from this repo —
replace `api.example.com` with your API hostname (3 places + cert paths), then:

```bash
sudo cp deploy/nginx.conf /etc/nginx/sites-available/iiuc-map
sudo ln -s /etc/nginx/sites-available/iiuc-map /etc/nginx/sites-enabled/
sudo apt install -y nginx certbot python3-certbot-nginx
sudo certbot --nginx -d api.montaherulislam.me
sudo systemctl reload nginx
```

**Firewall:** expose only SSH (22), HTTP (80, for certificate issuance) and
HTTPS (443). Port 3000 stays bound to localhost — never open it publicly.

```bash
sudo ufw allow OpenSSH && sudo ufw allow 80,443/tcp && sudo ufw enable
```

## 6. Point the frontend at the API

One change in `public/js/config.js` — replace the derived static fallback with
your API origin:

```js
window.IIUC_RUNTIME_CONFIG = {
  apiBaseUrl: meta('iiuc-api-base') || 'https://api.montaherulislam.me',
  socketUrl: meta('iiuc-socket-url'),
  basePath,
};
```

(The `socketUrl` meta defaults to `apiBaseUrl` in `app.js`, so Socket.IO uses
the same host.) Commit, push, and merge to `main` so GitHub Pages redeploys.
All API calls then go to your server with credentials; same-origin behavior on
a single-host deployment is unaffected.

## 7. Verify end-to-end

1. `curl https://api.montaherulislam.me/api/v1/health` → `{"ok":true,...}`
2. Open the deployed site → register a test account (stays **pending**).
3. Log in as the bootstrap admin → Admin → Users → approve the test account.
4. Log in as the test user → map shows campus data (no 404s), share live
   location from Map or Live Location page; open a second browser/session and
   confirm you can see the shared point; pause/stop work.
5. Admin dashboard loads stats (API-backed, not the static snapshot).

## 8. Updating, backup, rollback

```bash
# update
cd /srv/iiuc-map/repo
sudo -u iiucmap git pull
cd rust-backend && cargo build --release
sudo systemctl restart iiuc-map

# backup (stop the service first, or use sqlite3 .backup)
sudo cp data/app.db data/app.db.bak-$(date +%F)

# rollback frontend API change
# revert the config.js apiBaseUrl commit and redeploy Pages; rollback backend:
# git checkout <previous-commit> && cargo build --release && systemctl restart iiuc-map
```

**Do not run the Node and Rust backends against the same database at the same
time.** Switching backends invalidates sessions (users log in again; bcrypt
passwords carry over). See `docs/KNOWN_LIMITATIONS.md`.

## 9. Troubleshooting

| Symptom | Likely cause / fix |
|---|---|
| Build killed (OOM) on 1 GB VPS | Add swap first: `sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile`, then rebuild. |
| `curl localhost:3000` works, HTTPS fails | DNS A record not propagated yet, or ports 80/443 blocked (firewall/cloud panel). Check `journalctl -u caddy` / nginx error log. |
| Frontend loads but API calls 404/CORS errors | `CORS_ORIGIN` must exactly match the frontend origin (`https://montaherulislam.me`, no trailing slash/path). Check browser console + `journalctl -u iiuc-map`. |
| Login loops back to login page | `COOKIE_SECURE=true` requires HTTPS — with the proxy in place this is fine; if you test the API over plain HTTP on a LAN IP, set `COOKIE_SECURE=0` locally **only**. |
| Live location never appears for others | Proxy must pass WebSocket upgrades (Caddy does; nginx config in repo does). Also confirm both users are approved/active and the sharer's audience includes the viewer. |
| `database is locked` / permission errors | Only one instance may run (`systemctl status iiuc-map`), and `/srv/iiuc-map/repo/data` must be writable by user `iiucmap`. |
| Tiles show 403/grid | OSM volunteer tile policy — see `docs/MAP_TILES.md`; use `osm-de` or your own tile host via `TILE_PROVIDER`. |
| Map blank after deploy | Browser cache of old `config.js` — hard-refresh (`Ctrl+F5`), or check the Network tab for where `/api/v1/...` requests go. |

## 10. Free-tier caveat

Render/Railway/Fly can build and host this app, but their free tiers sleep
and have **ephemeral disks** — SQLite data (users, markers) is lost on
restart/redeploy. Fine for a short demo if you re-seed (`seed-campus` +
re-register admin), not for real use. A $4–6 VPS is the recommended setup
above; it also matches the project's ~0.5 core / 500 MB runtime budget
(the release build itself temporarily needs more RAM — step 2 note).

## References

- Runtime/config: `rust-backend/README.md`, `.env.example`
- Contract & decisions: `docs/RUST_CONVERSION_PLAN.md`, §8 of
  `docs/KNOWN_LIMITATIONS.md` (backend/deployment decisions)
- Split deployment (frontend/backend on different origins):
  `docs/SPLIT_DEPLOYMENT.md`
- Tiles policy: `docs/MAP_TILES.md`

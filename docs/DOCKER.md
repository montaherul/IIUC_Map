# Deploy with Docker (one command)

Runs the **full application** — Rust backend + frontend + SQLite — in a
single container. No Rust/Node toolchain needed on the host, only Docker.

## Run

From the repo root:

```bash
# optional but recommended: set secrets/bootstrap admin first
cp .env.example .env   # edit SESSION_SECRET + ADMIN_BOOTSTRAP_*

docker compose up --build -d
```

Then open **http://localhost:4003** — frontend, API, and live location
(Socket.IO) all serve same-origin from the one container. On first start
the entrypoint creates the databases and seeds the 183 campus features
automatically; later restarts reuse the persisted volume.

## Day-to-day commands

```bash
docker compose logs -f app      # follow server logs
docker compose ps               # status + health (healthy = /api/v1/health OK)
docker compose restart app      # restart the container
docker compose down             # stop (data volume is kept)
docker compose down -v          # stop AND delete all data (fresh start)
```

## Update after a code change

```bash
git pull
docker compose up --build -d
```

## Configuration

- **Ports:** the container serves everything on **4003** (host `4003:4003`).
  The Team 3 split-port dev setup (client 3003 / server 4003) is for local
  non-Docker development; in Docker there is one origin, so no CORS split.
  If 4003 is busy on your machine, change the left side of the port mapping
  in `docker-compose.yml` (e.g. `"4010:4003"`) and open that port instead.
- **Environment:** `.env` in the repo root is loaded if present
  (`SESSION_SECRET`, `ADMIN_BOOTSTRAP_EMAIL/PASSWORD`, … — see
  `.env.example`). Compose overrides `HOST`, `PORT`, DB paths, and
  `CORS_ORIGIN` for the container layout. **Set a real `SESSION_SECRET`**
  before real use (the binary warns while the dev default is in place).
- **Data:** SQLite databases live in the named volume `app-data`
  (`/build/data/db/` in the container) and survive rebuilds/restarts.
  Back up with `docker compose exec app cp /build/data/db/app.db /build/data/db/app.db.bak`
  then `docker volume inspect` / copy out, or stop the stack and archive
  the volume. `docker compose down -v` deletes everything.
- **Admin account:** created on first boot from `ADMIN_BOOTSTRAP_*` in
  `.env` (the same values as local dev). Change the password after first
  login (Profile → Security).
- **Behind a domain/HTTPS:** put Caddy/Nginx in front of port 4003 exactly
  as in `docs/DEPLOY_RUST.md` step 5 (`reverse_proxy 127.0.0.1:4003`), and
  set `BASE_URL=https://your-domain` + `CORS_ORIGIN=https://your-domain`
  in `.env`. The GitHub Pages frontend can also point at this backend via
  `apiBaseUrl` in `public/js/config.js` (see hint in that file).

## Troubleshooting

| Symptom | Fix |
|---|---|
| `port is already allocated` | Stop your local dev servers first (they use 4003), or change the host side of the port mapping. |
| Container exits immediately | `docker compose logs app` — usually a bad `.env` (e.g. non-numeric `PORT` overridden is fine; malformed lines are not). |
| Login loops / sessions lost on restart | Ensure the `app-data` volume exists (`docker volume ls`) — without it `down`/`up` recreates the DB each time. |
| First build is slow | Normal — Rust release build on first `up --build` (several minutes); later builds reuse layer cache. |
| Health check unhealthy | `docker compose logs app` + `docker compose exec app curl -s http://127.0.0.1:4003/api/v1/health` |

## How it works

- `Dockerfile` — multi-stage: builds `rust-backend` in a Rust image, then
  copies the binary + repo files (`public/`, `data/`, `src/db/`) into a slim
  Debian runtime. The binary resolves the repo root from its build-time path,
  so the runtime layout mirrors the repo at `/build`.
- `docker-entrypoint.sh` — seeds campus data on a fresh DB, then execs the
  server (migrations run on every startup).
- `docker-compose.yml` — one service, persistent DB volume, healthcheck.

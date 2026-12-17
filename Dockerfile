# syntax=docker/dockerfile:1
# IIUC Live Campus Map — one-command full-stack deployment (Rust backend +
# static frontend served same-origin). Build: `docker compose up --build`
# (see docs/DOCKER.md).

# ---- Build stage -----------------------------------------------------------
FROM rust:1-bookworm AS build

WORKDIR /build
COPY rust-backend/ rust-backend/
WORKDIR /build/rust-backend
RUN cargo build --release --locked

# ---- Runtime stage ---------------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*

# The binary resolves the repo root from its build-time manifest path
# (/build/rust-backend -> root /build), so the runtime layout mirrors the
# repo: public/, data/, src/db/ next to rust-backend/.
WORKDIR /build
COPY --from=build /build/rust-backend/target/release/iiuc-map-server /build/rust-backend/target/release/iiuc-map-server
COPY public/ public/
COPY data/ data/
COPY src/db/ src/db/
COPY docker-entrypoint.sh /build/docker-entrypoint.sh
RUN chmod +x /build/docker-entrypoint.sh && mkdir -p /build/data/db

ENV NODE_ENV=production \
    HOST=0.0.0.0 \
    PORT=4003 \
    DATABASE_PATH=/build/data/db/app.db \
    SESSION_DB_PATH=/build/data/db/sessions.db

EXPOSE 4003

HEALTHCHECK --interval=15s --timeout=5s --retries=5 \
  CMD curl -fs http://127.0.0.1:4003/api/v1/health || exit 1

ENTRYPOINT ["/build/docker-entrypoint.sh"]

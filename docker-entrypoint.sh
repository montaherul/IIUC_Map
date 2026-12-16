#!/bin/sh
set -e
cd /build

# Resolve the configured DB path (absolute in the image/compose defaults;
# tolerate a relative ./data/... value from a user .env).
DB_PATH="${DATABASE_PATH:-/build/data/db/app.db}"
case "$DB_PATH" in
  /*) ;;
  ./*) DB_PATH="/build/${DB_PATH#./}" ;;
  *) DB_PATH="/build/$DB_PATH" ;;
esac
mkdir -p "$(dirname "$DB_PATH")"

BIN=/build/rust-backend/target/release/iiuc-map-server

# First run on a fresh database volume: migrations run inside the binary on
# every startup; seed the 183 campus features once when the DB is new.
if [ ! -f "$DB_PATH" ]; then
  echo "[entrypoint] Fresh database - seeding campus data..."
  "$BIN" seed-campus
fi

exec "$BIN"

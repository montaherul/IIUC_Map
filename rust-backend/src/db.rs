//! Database bootstrap: pools, migrations and seed data.
//!
//! Ports `src/db/sqlite.js`, `src/db/migrate.js` and
//! `scripts/seed-iiuc-campus.js` from the Node implementation.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};
use tracing::info;

use crate::config::Config;
use crate::state::AppState;

/// `src/db/schema.sql`. Relative to `rust-backend/src/db.rs` the repo root is
/// two levels up (`rust-backend/src` -> `rust-backend` -> repo root).
const SCHEMA_SQL: &str = include_str!("../../src/db/schema.sql");

/// Migration files in `readdir` (filename) order, mirroring `migrate.js`.
const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0002_admin_extensions",
        include_str!("../../src/db/migrations/0002_admin_extensions.sql"),
    ),
    (
        "0002_plan2_validation",
        include_str!("../../src/db/migrations/0002_plan2_validation.sql"),
    ),
    (
        "0003_email_normalized_unique",
        include_str!("../../src/db/migrations/0003_email_normalized_unique.sql"),
    ),
    (
        "0003_plan2_search_map",
        include_str!("../../src/db/migrations/0003_plan2_search_map.sql"),
    ),
    (
        "0004_map_tiles",
        include_str!("../../src/db/migrations/0004_map_tiles.sql"),
    ),
    (
        "0005_approval_selected_audience",
        include_str!("../../src/db/migrations/0005_approval_selected_audience.sql"),
    ),
    (
        "0006_notices",
        include_str!("../../src/db/migrations/0006_notices.sql"),
    ),
];

/// Committed OpenStreetMap extract used by `scripts/seed-iiuc-campus.js`.
const CAMPUS_GEOJSON: &str = include_str!("../../data/iiuc-campus.geojson");

const CATEGORY_NAMES: [&str; 3] = ["Buildings", "Roads & Paths", "Campus Facilities"];

/// Open both SQLite databases, creating their parent directories first.
///
/// Every connection gets foreign keys, WAL journaling and a busy timeout, just
/// like the `db.serialize(...)` block in `src/db/sqlite.js`.
pub async fn connect_pools(config: &Config) -> Result<(SqlitePool, SqlitePool)> {
    let db = connect_pool(&config.database_path, "database").await?;
    let session_db = connect_pool(&config.session_db_path, "session database").await?;
    Ok((db, session_db))
}

async fn connect_pool(path: &Path, label: &str) -> Result<SqlitePool> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("failed to create parent directory for {label}: {}", parent.display())
        })?;
    }

    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                sqlx::query("PRAGMA foreign_keys = ON").execute(&mut *conn).await?;
                // Setting journal_mode on every connection is harmless; WAL is
                // persistent in the database file.
                sqlx::query("PRAGMA journal_mode = WAL").execute(&mut *conn).await?;
                sqlx::query("PRAGMA busy_timeout = 5000").execute(&mut *conn).await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .with_context(|| format!("failed to connect {label} at {}", path.display()))?;

    sqlx::query("SELECT 1")
        .execute(&pool)
        .await
        .with_context(|| format!("failed to verify {label} connection"))?;

    Ok(pool)
}

/// Reproduce `src/db/migrate.js`: baseline schema, sorted migrations with the
/// same error tolerance, then the seed step.
pub async fn run_migrations(state: &AppState) -> Result<()> {
    let pool = &state.db;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             name TEXT PRIMARY KEY,
             applied_at TEXT NOT NULL
         )",
    )
    .execute(pool)
    .await
    .context("failed to create schema_migrations table")?;

    if !migration_applied(pool, "0001_baseline").await? {
        sqlx::raw_sql(SCHEMA_SQL)
            .execute(pool)
            .await
            .context("failed to apply 0001_baseline schema")?;
        mark_applied(pool, "0001_baseline").await?;
    }

    for &(name, sql) in MIGRATIONS {
        if migration_applied(pool, name).await? {
            continue;
        }

        if let Err(error) = sqlx::raw_sql(sql).execute(pool).await {
            let message = error.to_string().to_lowercase();
            if message.contains("duplicate column name") || message.contains("already exists") {
                mark_applied(pool, name).await?;
                continue;
            }

            // `0002_plan2_validation` builds a new sharing_preferences table;
            // that rebuild may partially apply, so fall back to the one column
            // whose absence actually breaks later queries.
            if name == "0002_plan2_validation" {
                match sqlx::query("ALTER TABLE campus_locations ADD COLUMN boundary_geojson TEXT")
                    .execute(pool)
                    .await
                {
                    Ok(_) => {}
                    Err(fallback)
                        if !fallback
                            .to_string()
                            .to_lowercase()
                            .contains("duplicate column name") =>
                    {
                        return Err(anyhow::Error::new(error).context(format!(
                            "migration {name} failed; boundary_geojson fallback also failed: \
                             {fallback}"
                        )));
                    }
                    Err(_) => {}
                }
                mark_applied(pool, name).await?;
                continue;
            }

            return Err(anyhow::Error::new(error).context(format!("migration {name} failed")));
        }

        mark_applied(pool, name).await?;
    }

    // `migrate()` calls `seed()` after all migrations succeed.
    seed(state).await?;
    Ok(())
}

async fn migration_applied(pool: &SqlitePool, name: &str) -> Result<bool> {
    let found: Option<i64> = sqlx::query_scalar("SELECT 1 FROM schema_migrations WHERE name = ?")
        .bind(name)
        .fetch_optional(pool)
        .await
        .with_context(|| format!("failed to check migration {name}"))?;
    Ok(found.is_some())
}

async fn mark_applied(pool: &SqlitePool, name: &str) -> Result<()> {
    sqlx::query("INSERT OR IGNORE INTO schema_migrations(name, applied_at) VALUES (?, ?)")
        .bind(name)
        .bind(iso_now())
        .execute(pool)
        .await
        .with_context(|| format!("failed to mark migration {name} applied"))?;
    Ok(())
}

/// Run on every startup (also called at the end of the migration sequence).
pub async fn seed(state: &AppState) -> Result<()> {
    let pool = &state.db;

    for role in ["admin", "teacher", "student"] {
        sqlx::query("INSERT OR IGNORE INTO roles(name) VALUES (?)")
            .bind(role)
            .execute(pool)
            .await
            .context("failed to seed roles")?;
    }

    for (name, kind) in [
        ("Academic", "campus"),
        ("Administrative", "campus"),
        ("Facility", "campus"),
        ("General", "marker"),
    ] {
        sqlx::query("INSERT OR IGNORE INTO categories(name, kind) VALUES (?, ?)")
            .bind(name)
            .bind(kind)
            .execute(pool)
            .await
            .context("failed to seed categories")?;
    }

    let email_raw = state.config.admin_bootstrap_email.as_str();
    let password_raw = state.config.admin_bootstrap_password.as_str();
    if email_raw.is_empty() || password_raw.is_empty() {
        return Ok(());
    }

    let email = email_raw.trim().to_lowercase();
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = ?")
        .bind(email.as_str())
        .fetch_optional(pool)
        .await
        .context("failed to look up bootstrap admin")?;
    if existing.is_some() {
        return Ok(());
    }

    let role_id: i64 = sqlx::query_scalar("SELECT id FROM roles WHERE name = 'admin'")
        .fetch_one(pool)
        .await
        .context("admin role missing after seeding roles")?;

    let password = password_raw.to_string();
    let hash = tokio::task::spawn_blocking(move || bcrypt::hash(password, 12))
        .await
        .context("bcrypt hashing task failed")?
        .context("failed to hash bootstrap admin password")?;

    let now = iso_now();
    sqlx::query(
        "INSERT INTO users(email, password_hash, display_name, role_id, created_at, updated_at) \
         VALUES (?, ?, 'Administrator', ?, ?, ?)",
    )
    .bind(email.as_str())
    .bind(hash.as_str())
    .bind(role_id)
    .bind(now.as_str())
    .bind(now.as_str())
    .execute(pool)
    .await
    .context("failed to insert bootstrap admin user")?;

    // `expires_at` is left NULL; `is_active` / `approval_status` use column
    // defaults (1 and 'approved' as set by migration 0005).
    sqlx::query(
        "INSERT INTO sharing_preferences(user_id, is_sharing, audience, updated_at) \
         SELECT id, 0, 'none', ? FROM users WHERE email = ?",
    )
    .bind(now.as_str())
    .bind(email.as_str())
    .execute(pool)
    .await
    .context("failed to seed bootstrap admin sharing preferences")?;

    Ok(())
}

/// Port of `scripts/seed-iiuc-campus.js`. Idempotent: only OSM-sourced rows are
/// replaced.
pub async fn seed_campus(state: &AppState) -> Result<()> {
    let data: Value =
        serde_json::from_str(CAMPUS_GEOJSON).context("failed to parse data/iiuc-campus.geojson")?;
    if data.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        bail!("data/iiuc-campus.geojson is not a GeoJSON FeatureCollection");
    }
    let Some(features) = data.get("features").and_then(Value::as_array) else {
        bail!("data/iiuc-campus.geojson is not a GeoJSON FeatureCollection");
    };

    let mut conn = state
        .db
        .acquire()
        .await
        .context("failed to acquire database connection for campus seed")?;

    // `seed-iiuc-campus.js` insists on foreign keys being enabled.
    let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&mut *conn)
        .await?;
    if foreign_keys != 1 {
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await?;
        let again: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&mut *conn)
            .await?;
        if again != 1 {
            bail!("Could not enable PRAGMA foreign_keys");
        }
    }

    for name in CATEGORY_NAMES {
        sqlx::query("INSERT OR IGNORE INTO categories(name, kind, is_active) VALUES (?, 'campus', 1)")
            .bind(name)
            .execute(&mut *conn)
            .await
            .context("failed to ensure campus categories")?;
    }

    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, name FROM categories WHERE kind = 'campus' AND name IN (?, ?, ?)",
    )
    .bind(CATEGORY_NAMES[0])
    .bind(CATEGORY_NAMES[1])
    .bind(CATEGORY_NAMES[2])
    .fetch_all(&mut *conn)
    .await
    .context("failed to load campus categories")?;
    let mut category_ids = HashMap::with_capacity(rows.len());
    for (id, name) in rows {
        category_ids.insert(name, id);
    }
    for name in CATEGORY_NAMES {
        if !category_ids.contains_key(name) {
            bail!("Category not found after insert: {name}");
        }
    }

    let created_by: Option<i64> = sqlx::query_scalar(
        "SELECT u.id FROM users u JOIN roles r ON r.id = u.role_id \
         WHERE r.name = 'admin' AND u.is_active = 1 ORDER BY u.id LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .context("failed to look up active admin for campus seed")?;

    // Validate and compute anchors before opening the write transaction.
    let mut prepared = Vec::with_capacity(features.len());
    for (index, feature) in features.iter().enumerate() {
        let props = validate_feature(feature, index)?;
        let geometry = feature.get("geometry").ok_or_else(|| anyhow!("feature #{index}: missing geometry"))?;
        let (lon, lat) = label_position(geometry)?;
        if !lon.is_finite() || !lat.is_finite() {
            bail!("feature #{index}: computed non-finite label position");
        }
        let boundary = serde_json::to_string(&feature["geometry"])
            .with_context(|| format!("feature #{index}: failed to serialize geometry"))?;
        prepared.push(PreparedFeature {
            props,
            lon,
            lat,
            boundary,
        });
    }

    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *conn)
        .await
        .context("failed to begin campus seed transaction")?;

    let work = insert_campus_rows(&mut conn, &prepared, &category_ids, created_by).await;

    let (deleted, inserted, kinds) = match work {
        Ok(values) => values,
        Err(error) => {
            // Best effort: the transaction may already be rolled back.
            let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
            return Err(error).context("campus seed transaction rolled back");
        }
    };

    // Re-read and re-parse every stored boundary, just like the JS script.
    let stored: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, boundary_geojson FROM campus_locations \
         WHERE source LIKE 'OpenStreetMap %'",
    )
    .fetch_all(&mut *conn)
    .await
    .context("failed to re-read stored campus boundaries")?;
    for (id, boundary) in &stored {
        let geometry: Value = serde_json::from_str(boundary)
            .with_context(|| format!("stored boundary for row {id} is not valid JSON"))?;
        if geometry.get("type").and_then(Value::as_str).is_none()
            || !geometry.get("coordinates").is_some_and(Value::is_array)
        {
            bail!("Stored boundary for row {id} is not valid GeoJSON geometry");
        }
    }

    let by_category: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.name AS category, COUNT(*) AS count \
         FROM campus_locations l JOIN categories c ON c.id = l.category_id \
         WHERE l.source LIKE 'OpenStreetMap %' \
         GROUP BY c.name ORDER BY c.name",
    )
    .fetch_all(&mut *conn)
    .await
    .context("failed to count campus locations by category")?;
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM campus_locations WHERE source LIKE 'OpenStreetMap %'",
    )
    .fetch_one(&mut *conn)
    .await
    .context("failed to count campus locations")?;

    info!(
        "Campus seed: loaded {} features, deleted {} previous OSM rows, inserted {} rows \
         (building={}, road={}, poi={}); total OSM rows={}; parsed {} boundaries; \
         created_by={:?}",
        features.len(),
        deleted,
        inserted,
        kinds[0],
        kinds[1],
        kinds[2],
        total,
        stored.len(),
        created_by,
    );
    for (category, count) in &by_category {
        info!("  {category}: {count}");
    }

    Ok(())
}

/// Writes all prepared OSM rows inside the transaction opened by `seed_campus`.
async fn insert_campus_rows(
    conn: &mut sqlx::sqlite::SqliteConnection,
    prepared: &[PreparedFeature],
    category_ids: &HashMap<String, i64>,
    created_by: Option<i64>,
) -> Result<(u64, usize, [usize; 3])> {
    let deleted = sqlx::query("DELETE FROM campus_locations WHERE source LIKE 'OpenStreetMap %'")
        .execute(&mut *conn)
        .await?
        .rows_affected();

    let now = iso_now();
    let mut inserted = 0usize;
    let mut kinds = [0usize; 3]; // building, road, poi

    for item in prepared {
        let name = item
            .props
            .name
            .clone()
            .unwrap_or_else(|| fallback_name(&item.props));
        let category_id = *category_ids
            .get(&item.props.category)
            .context("campus category id missing")?;

        sqlx::query(
            "INSERT INTO campus_locations \
             (name, description, latitude, longitude, boundary_geojson, category_id, source, \
              is_verified, is_active, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, 0, 1, ?, ?, ?)",
        )
        .bind(name)
        .bind(item.props.description.as_str())
        .bind(item.lat)
        .bind(item.lon)
        .bind(item.boundary.as_str())
        .bind(category_id)
        .bind(item.props.source.as_str())
        .bind(created_by)
        .bind(now.as_str())
        .bind(now.as_str())
        .execute(&mut *conn)
        .await?;

        inserted += 1;
        match item.props.kind.as_str() {
            "building" => kinds[0] += 1,
            "road" => kinds[1] += 1,
            _ => kinds[2] += 1,
        }
    }

    sqlx::query("COMMIT").execute(&mut *conn).await?;
    Ok((deleted, inserted, kinds))
}

/// ISO-8601 UTC timestamp with milliseconds, e.g. `2026-01-02T03:04:05.678Z`.
fn iso_now() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
        now.millisecond(),
    )
}

struct Props {
    osm_type: String,
    osm_id: i64,
    name: Option<String>,
    kind: String,
    category: String,
    source: String,
    description: String,
}

struct PreparedFeature {
    props: Props,
    lon: f64,
    lat: f64,
    boundary: String,
}

fn validate_feature(feature: &Value, index: usize) -> Result<Props> {
    let where_ = format!("feature #{index}");
    if feature.get("type").and_then(Value::as_str) != Some("Feature") {
        bail!("{where_}: not a GeoJSON Feature");
    }
    let props = feature
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("{where_}: missing properties"))?;
    for key in [
        "osmType",
        "osmId",
        "name",
        "kind",
        "category",
        "source",
        "description",
    ] {
        if !props.contains_key(key) {
            bail!("{where_}: missing property {key}");
        }
    }

    let osm_type = props["osmType"]
        .as_str()
        .filter(|value| matches!(*value, "way" | "node" | "relation"))
        .ok_or_else(|| anyhow!("{where_}: bad osmType"))?
        .to_string();
    let osm_id = props["osmId"]
        .as_i64()
        .filter(|value| *value > 0)
        .ok_or_else(|| anyhow!("{where_}: bad osmId"))?;
    let name = match &props["name"] {
        Value::Null => None,
        Value::String(value) => Some(value.clone()),
        _ => bail!("{where_}: name must be string or null"),
    };
    let kind = props["kind"]
        .as_str()
        .filter(|value| matches!(*value, "building" | "road" | "poi"))
        .ok_or_else(|| anyhow!("{where_}: bad kind"))?
        .to_string();
    let category = props["category"]
        .as_str()
        .filter(|value| CATEGORY_NAMES.contains(value))
        .ok_or_else(|| anyhow!("{where_}: bad category"))?
        .to_string();
    let source = props["source"]
        .as_str()
        .filter(|value| value.starts_with("OpenStreetMap "))
        .ok_or_else(|| anyhow!("{where_}: bad source"))?
        .to_string();
    let description = props["description"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| props["description"].to_string());

    let geometry = feature
        .get("geometry")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("{where_}: missing geometry"))?;
    let coordinates = geometry
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("{where_}: missing geometry coordinates"))?;
    let expected: &[&str] = match kind.as_str() {
        "building" => &["Polygon", "MultiPolygon"],
        "road" => &["LineString", "MultiLineString"],
        _ => &["Point", "Polygon", "MultiPolygon"],
    };
    let geometry_type = geometry.get("type").and_then(Value::as_str).unwrap_or("");
    if !expected.contains(&geometry_type) {
        bail!("{where_}: geometry {geometry_type} not allowed for {kind}");
    }
    check_coordinates(coordinates, &where_)?;

    Ok(Props {
        osm_type,
        osm_id,
        name,
        kind,
        category,
        source,
        description,
    })
}

/// Recursive equivalent of `checkCoordinates` in the JS seed script.
fn check_coordinates(coordinates: &[Value], where_: &str) -> Result<()> {
    if coordinates.first().is_some_and(Value::is_number) {
        let (lon, lat) = as_coord(coordinates, where_)?;
        if !lon.is_finite() || !lat.is_finite() {
            bail!("{where_}: non-finite coordinate");
        }
        if !(91.7..=91.75).contains(&lon) || !(22.48..=22.51).contains(&lat) {
            bail!("{where_}: coordinate outside expected IIUC area ({lon}, {lat})");
        }
        return Ok(());
    }
    for part in coordinates {
        let nested = part
            .as_array()
            .ok_or_else(|| anyhow!("{where_}: coordinates must be arrays"))?;
        check_coordinates(nested, where_)?;
    }
    Ok(())
}

fn as_coord(pair: &[Value], where_: &str) -> Result<(f64, f64)> {
    let lon = pair
        .first()
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow!("{where_}: bad longitude"))?;
    let lat = pair
        .get(1)
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow!("{where_}: bad latitude"))?;
    Ok((lon, lat))
}

fn ring_of(geometry: &Value) -> Option<&[Value]> {
    let coordinates = geometry.get("coordinates")?.as_array()?;
    match geometry.get("type")?.as_str()? {
        "Polygon" => coordinates.first()?.as_array().map(Vec::as_slice),
        "MultiPolygon" => coordinates
            .first()?
            .as_array()?
            .first()?
            .as_array()
            .map(Vec::as_slice),
        _ => None,
    }
}

/// Area-weighted centroid of a polygon's first ring (lon, lat).
fn area_centroid(ring: &[Value]) -> Result<(f64, f64)> {
    let points = ring
        .iter()
        .map(|point| {
            let array = point
                .as_array()
                .ok_or_else(|| anyhow!("polygon ring coordinate must be an array"))?;
            as_coord(array, "polygon ring")
        })
        .collect::<Result<Vec<_>>>()?;

    let count = points.len() as f64;
    let mut origin_x = 0.0;
    let mut origin_y = 0.0;
    for &(lon, lat) in &points {
        origin_x += lon;
        origin_y += lat;
    }
    origin_x /= count;
    origin_y /= count;

    let mut area2 = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut previous = points[points.len() - 1];
    for &current in &points {
        let x0 = previous.0 - origin_x;
        let y0 = previous.1 - origin_y;
        let x1 = current.0 - origin_x;
        let y1 = current.1 - origin_y;
        let cross = x0 * y1 - x1 * y0;
        area2 += cross;
        cx += (x0 + x1) * cross;
        cy += (y0 + y1) * cross;
        previous = current;
    }

    if area2.abs() < 1e-14 {
        Ok((origin_x, origin_y))
    } else {
        Ok((cx / (3.0 * area2) + origin_x, cy / (3.0 * area2) + origin_y))
    }
}

/// Midpoint along a line, with longitude scaled by cos(latitude).
fn line_midpoint(line: &[Value]) -> Result<(f64, f64)> {
    let points = line
        .iter()
        .map(|point| {
            let array = point
                .as_array()
                .ok_or_else(|| anyhow!("line coordinate must be an array"))?;
            as_coord(array, "line")
        })
        .collect::<Result<Vec<_>>>()?;
    if points.is_empty() {
        bail!("line without coordinates");
    }

    let scale = ((points[0].1 * std::f64::consts::PI) / 180.0).cos();
    let mut lengths = Vec::with_capacity(points.len().saturating_sub(1));
    let mut total = 0.0;
    for pair in points.windows(2) {
        let dx = (pair[1].0 - pair[0].0) * scale;
        let dy = pair[1].1 - pair[0].1;
        let length = dx.hypot(dy);
        lengths.push(length);
        total += length;
    }
    if total == 0.0 {
        return Ok(points[0]);
    }

    let mut remaining = total / 2.0;
    for (index, &length) in lengths.iter().enumerate() {
        if remaining <= length {
            let ratio = if length == 0.0 { 0.0 } else { remaining / length };
            return Ok((
                points[index].0 + (points[index + 1].0 - points[index].0) * ratio,
                points[index].1 + (points[index + 1].1 - points[index].1) * ratio,
            ));
        }
        remaining -= length;
    }
    Ok(points[points.len() - 1])
}

fn label_position(geometry: &Value) -> Result<(f64, f64)> {
    let coordinates = geometry
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("missing geometry coordinates for type {}", geometry.get("type").and_then(Value::as_str).unwrap_or("?")))?;
    match geometry.get("type").and_then(Value::as_str).unwrap_or("") {
        "Point" => as_coord(coordinates, "Point"),
        "LineString" => line_midpoint(coordinates),
        "MultiLineString" => {
            let first = coordinates
                .first()
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow!("MultiLineString without a usable line"))?;
            line_midpoint(first)
        }
        "Polygon" | "MultiPolygon" => {
            let ring = ring_of(geometry).ok_or_else(|| anyhow!("polygon without a usable ring"))?;
            if ring.len() < 3 {
                bail!("polygon without a usable ring");
            }
            area_centroid(ring)
        }
        other => bail!("unsupported geometry type {other}"),
    }
}

fn fallback_name(props: &Props) -> String {
    let label = match props.kind.as_str() {
        "building" => "building",
        "road" => "road",
        _ => "campus facility",
    };
    format!("Unnamed {label} (OSM {}/{})", props.osm_type, props.osm_id)
}

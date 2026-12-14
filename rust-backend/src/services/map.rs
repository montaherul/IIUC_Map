//! Campus GeoJSON service, ported from `src/modules/map/service.js`.
//!
//! The GeoJSON document is embedded at compile time. The JS implementation
//! annotated every feature with `__iiucId` while loading; here the cached
//! document is left untouched and the id is computed on demand for search
//! results only, so `GET /api/v1/map/geojson` returns the source document.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde_json::{json, Map, Value};
use time::OffsetDateTime;

/// `GEOJSON_PATH` from service.js. Also tried at runtime for `stat`-like data.
const GEOJSON_PATH: &str = "../../../data/iiuc-campus.geojson";
const GEOJSON_SRC: &str = include_str!("../../../data/iiuc-campus.geojson");
const DEFAULT_HEIGHT_M: i64 = 9;
const DEFAULT_ZOOM: i64 = 16;
const ATTRIBUTION: &str = "&copy; OpenStreetMap contributors";
const LICENSE: &str = "ODbL-1.0";
const GEOMETRY_NOTE: &str =
    "Building footprints come from OpenStreetMap. Height is not present in the source data, \
     so 3D heights are estimated at 9 m and must not be presented as measured values.";
/// Used when the embedded file cannot be stat'ed from the current directory.
const FALLBACK_UPDATED_AT: &str = "2026-01-01T00:00:00.000Z";

/// Mirrors the JS module-level `cached` object: `{ geojson, metadata }`.
static CACHE: OnceLock<Value> = OnceLock::new();

/// JS truthiness for the scalar JSON types.
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number
            .as_f64()
            .is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(_) => true,
    }
}

/// JS `String(value)` for the scalar JSON types used by the data file.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(other) => other.to_string(),
    }
}

/// JS `String(value || '')` — falsy values become the empty string.
fn prop_string(props: Option<&Value>, key: &str) -> String {
    let value = props.and_then(|props| props.get(key));
    if js_truthy(value) {
        js_string(value)
    } else {
        String::new()
    }
}

/// `featureId(feature, index)` — computed for search items only.
fn feature_id(feature: &Value, index: usize) -> String {
    let props = feature.get("properties");
    let osm_type = props.and_then(|props| props.get("osmType"));
    let osm_id = props.and_then(|props| props.get("osmId"));
    if js_truthy(osm_type) && js_truthy(osm_id) {
        format!("{}/{}", js_string(osm_type), js_string(osm_id))
    } else {
        format!("feature/{index}")
    }
}

/// Port of `walkCoordinates`: pairs of numbers are visited, other arrays are
/// walked recursively.
fn walk_coordinates(coords: &Value, visit: &mut impl FnMut(f64, f64)) {
    let Some(array) = coords.as_array() else {
        return;
    };
    if let (Some(first), Some(second)) = (array.first(), array.get(1)) {
        if let (Some(lng), Some(lat)) = (first.as_f64(), second.as_f64()) {
            visit(lng, lat);
            return;
        }
    }
    for item in array {
        walk_coordinates(item, visit);
    }
}

/// Port of `bboxOfGeometry`: `[minLng, minLat, maxLng, maxLat]`.
fn bbox_of_geometry(geometry: Option<&Value>) -> Option<[f64; 4]> {
    let coords = geometry?.get("coordinates")?;
    if coords.is_null() {
        return None;
    }

    let mut min_lng = f64::INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lng = f64::NEG_INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    walk_coordinates(coords, &mut |lng, lat| {
        if !lng.is_finite() || !lat.is_finite() {
            return;
        }
        if lng < min_lng {
            min_lng = lng;
        }
        if lat < min_lat {
            min_lat = lat;
        }
        if lng > max_lng {
            max_lng = lng;
        }
        if lat > max_lat {
            max_lat = lat;
        }
    });

    if !min_lng.is_finite() || !min_lat.is_finite() {
        return None;
    }
    Some([min_lng, min_lat, max_lng, max_lat])
}

/// Port of `centerOfBbox`.
fn center_of_bbox(bbox: [f64; 4]) -> [f64; 2] {
    [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0]
}

/// Port of `mergeBbox`.
fn merge_bbox(target: Option<[f64; 4]>, bbox: Option<[f64; 4]>) -> Option<[f64; 4]> {
    match (target, bbox) {
        (_, None) => target,
        (None, Some(bbox)) => Some(bbox),
        (Some(target), Some(bbox)) => Some([
            target[0].min(bbox[0]),
            target[1].min(bbox[1]),
            target[2].max(bbox[2]),
            target[3].max(bbox[3]),
        ]),
    }
}

/// `Date.prototype.toISOString()`-compatible UTC timestamp with milliseconds.
fn format_iso(datetime: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second(),
        datetime.millisecond(),
    )
}

/// Equivalent of `fs.statSync(GEOJSON_PATH)`: `mtime` and `size`. The literal
/// relative path is tried first, then a path derived from the manifest
/// directory, then a repo-root-relative path. If none exists, a fixed ISO
/// timestamp and the byte length of the embedded source are used.
fn file_metadata() -> (String, u64) {
    let manifest_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent();
    let mut candidates = vec![PathBuf::from(GEOJSON_PATH)];
    if let Some(root) = manifest_root {
        candidates.push(root.join("data/iiuc-campus.geojson"));
    }
    candidates.push(PathBuf::from("data/iiuc-campus.geojson"));

    for path in candidates {
        if let Ok(stat) = std::fs::metadata(path) {
            let updated_at = stat
                .modified()
                .ok()
                .map(|modified| format_iso(OffsetDateTime::from(modified)))
                .unwrap_or_else(|| FALLBACK_UPDATED_AT.to_string());
            return (updated_at, stat.len());
        }
    }
    (FALLBACK_UPDATED_AT.to_string(), GEOJSON_SRC.len() as u64)
}

/// Port of `loadGeojson()`, returning the JS `cached` object.
fn load_geojson() -> Value {
    let geojson: Value = serde_json::from_str(GEOJSON_SRC)
        .expect("Campus GeoJSON must be a FeatureCollection.");
    if geojson.get("type").and_then(Value::as_str) != Some("FeatureCollection")
        || !geojson.get("features").is_some_and(Value::is_array)
    {
        panic!("Campus GeoJSON must be a FeatureCollection.");
    }

    let mut total = 0usize;
    let mut buildings = 0usize;
    let mut roads = 0usize;
    let mut facilities = 0usize;
    let mut named = 0usize;
    let mut bounds: Option<[f64; 4]> = None;

    for feature in geojson["features"].as_array().expect("checked above") {
        let props = feature.get("properties");
        total += 1;
        match prop_string(props, "kind").to_lowercase().as_str() {
            "building" => buildings += 1,
            "road" => roads += 1,
            "poi" => facilities += 1,
            _ => {}
        }
        if js_truthy(props.and_then(|props| props.get("name"))) {
            named += 1;
        }
        bounds = merge_bbox(bounds, bbox_of_geometry(feature.get("geometry")));
    }

    let center = bounds
        .map(center_of_bbox)
        .map(|center| json!(center))
        .unwrap_or_else(|| json!([22.495154, 91.724368]));
    let bounds = bounds.map(|bounds| json!(bounds)).unwrap_or(Value::Null);
    let (updated_at, size_bytes) = file_metadata();

    let mut counts = Map::new();
    counts.insert("total".to_string(), json!(total));
    counts.insert("buildings".to_string(), json!(buildings));
    counts.insert("roads".to_string(), json!(roads));
    counts.insert("facilities".to_string(), json!(facilities));
    counts.insert("named".to_string(), json!(named));

    let mut metadata = Map::new();
    metadata.insert("source".to_string(), json!("data/iiuc-campus.geojson"));
    metadata.insert("sourceFormat".to_string(), json!("GeoJSON"));
    metadata.insert("license".to_string(), json!(LICENSE));
    metadata.insert("attribution".to_string(), json!(ATTRIBUTION));
    metadata.insert("updatedAt".to_string(), json!(updated_at));
    metadata.insert("sizeBytes".to_string(), json!(size_bytes));
    metadata.insert("counts".to_string(), Value::Object(counts));
    metadata.insert("bounds".to_string(), bounds);
    metadata.insert("center".to_string(), center);
    metadata.insert("defaultZoom".to_string(), json!(DEFAULT_ZOOM));
    metadata.insert("heightMode".to_string(), json!("estimated"));
    metadata.insert("defaultHeightM".to_string(), json!(DEFAULT_HEIGHT_M));
    metadata.insert("geometryNote".to_string(), json!(GEOMETRY_NOTE));

    let mut cached = Map::new();
    cached.insert("geojson".to_string(), geojson);
    cached.insert("metadata".to_string(), Value::Object(metadata));
    Value::Object(cached)
}

/// Port of `getGeojson()`.
pub fn geojson() -> &'static Value {
    CACHE
        .get_or_init(load_geojson)
        .get("geojson")
        .expect("cached geojson")
}

/// Port of `getMetadata()`.
pub fn metadata() -> Value {
    CACHE
        .get_or_init(load_geojson)
        .get("metadata")
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// Mirrors `Math.max(1, Math.min(Number(limit) || 20, 50))`.
fn parse_limit(limit: Option<&str>) -> usize {
    let parsed = limit.and_then(|value| value.trim().parse::<f64>().ok());
    let number = match parsed {
        Some(number) if number != 0.0 && !number.is_nan() => number,
        _ => 20.0,
    };
    let clamped = if number == f64::INFINITY {
        50.0
    } else if number == f64::NEG_INFINITY {
        1.0
    } else {
        number.clamp(1.0, 50.0)
    };
    clamped as usize
}

/// Port of `searchFeatures(query, limit)`: returns the JSON array of items.
pub fn search(query: &str, limit: Option<&str>) -> Value {
    let term = query.trim().to_lowercase();
    if term.is_empty() {
        return Value::Array(Vec::new());
    }

    let empty_features: Vec<Value> = Vec::new();
    let document = geojson();
    let features = document
        .get("features")
        .and_then(Value::as_array)
        .unwrap_or(&empty_features);
    let mut results: Vec<(i64, String, Value)> = Vec::new();
    for (index, feature) in features.iter().enumerate() {
        let props = feature.get("properties");
        let name = prop_string(props, "name");
        let category = prop_string(props, "category");
        let description = prop_string(props, "description");
        let kind = prop_string(props, "kind");
        let haystack = format!("{name} {category} {description} {kind}").to_lowercase();
        if !haystack.contains(&term) {
            continue;
        }

        let Some(bbox) = bbox_of_geometry(feature.get("geometry")) else {
            continue;
        };
        let center = center_of_bbox(bbox);
        let lower_name = name.to_lowercase();
        let score = if lower_name == term {
            0
        } else if lower_name.starts_with(&term) {
            1
        } else if !name.is_empty() {
            2
        } else {
            3
        };

        let display_name = if name.is_empty() {
            if kind.is_empty() {
                "Unnamed feature".to_string()
            } else {
                format!("Unnamed {kind}")
            }
        } else {
            name.clone()
        };

        let item = json!({
            "id": feature_id(feature, index),
            "name": display_name.clone(),
            "kind": if kind.is_empty() { "feature".to_string() } else { kind.clone() },
            "category": category,
            "description": description,
            "source": prop_string(props, "source"),
            "center": center,
            "bbox": bbox,
            "score": score,
        });
        results.push((score, display_name, item));
    }

    // JS: `a.score - b.score || a.name.localeCompare(b.name)`. Rust's `cmp` on
    // `String` is the documented deviation from locale-aware comparison.
    results.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });

    let items = results
        .into_iter()
        .take(parse_limit(limit))
        .map(|(_, _, item)| item)
        .collect();
    Value::Array(items)
}

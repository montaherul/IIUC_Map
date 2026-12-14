//! Port of `src/utils/validation.js`.
//!
//! Every check returns the exact same message and status as the Node backend.
//! Values are `serde_json::Value` because HTTP bodies are decoded to JSON in the
//! handlers; `null` maps to `Option::None` exactly like JavaScript's `null`.

use serde_json::Value;

use crate::error::{ApiError, ApiResult};

/// Mirrors the `LIMITS` object in `validation.js`. Field names intentionally
/// keep the JavaScript camelCase spelling so route modules can read them the
/// same way as the Node code.
#[allow(non_snake_case)]
// Some limits mirror Node's LIMITS for parity even where Rust currently
// validates inline (source/audienceMax/geoJsonMaxBytes).
#[allow(dead_code)]
pub struct Limits {
    pub email: u64,
    pub passwordMin: u64,
    pub passwordMax: u64,
    pub displayName: u64,
    pub title: u64,
    pub description: u64,
    pub categoryName: u64,
    pub campusName: u64,
    pub source: u64,
    pub reason: u64,
    pub audienceMax: u64,
    pub selectedAudienceMax: u64,
    pub accuracyMaxMeters: u64,
    pub expiryMaxDays: u64,
    pub geoJsonMaxBytes: u64,
}

pub const LIMITS: Limits = Limits {
    email: 254,
    passwordMin: 8,
    passwordMax: 128,
    displayName: 100,
    title: 120,
    description: 2000,
    categoryName: 80,
    campusName: 160,
    source: 300,
    reason: 500,
    audienceMax: 30,
    selectedAudienceMax: 100,
    accuracyMaxMeters: 100_000,
    expiryMaxDays: 1,
    geoJsonMaxBytes: 200_000,
};

pub const AUDIENCES: &[&str] = &[
    "none",
    "students",
    "teachers",
    "all_authenticated",
    "campus",
    "selected",
];

pub const SHARE_AUDIENCES: &[&str] = &[
    "students",
    "teachers",
    "all_authenticated",
    "campus",
    "selected",
];

/// JavaScript's `v == null || v === ''` check, which treats both `null` and the
/// empty string as "absent" (but not `0`, `false` or `[]`).
fn is_absent(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// JavaScript's `.length` counts UTF-16 code units, not Rust chars or bytes.
fn js_length(s: &str) -> u64 {
    s.encode_utf16().count() as u64
}

/// A small stand-in for the conservative email regex
/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`.
fn email_format_valid(s: &str) -> bool {
    let mut parts = s.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.chars().any(|c| c.is_whitespace() || c == '@')
        || domain.is_empty()
        || domain.chars().any(|c| c.is_whitespace() || c == '@')
    {
        return false;
    }
    // The dot must have at least one non-whitespace/non-@ character on each
    // side. Dots themselves are allowed inside `[^\s@]+`, so `a..b` is valid.
    domain
        .char_indices()
        .any(|(i, c)| c == '.' && i > 0 && i + c.len_utf8() < domain.len())
}

/// `Number(v)` in JavaScript, restricted to the JSON value kinds that can
/// represent a number. Returns `None` for values JS would turn into `NaN`.
fn js_number(v: &Value) -> Option<f64> {
    match v {
        Value::Null => Some(0.0),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => js_number_string(s),
        // `Number([x])` uses the single element; `Number([])` is 0.
        Value::Array(items) => match items.len() {
            0 => Some(0.0),
            1 => js_number(&items[0]),
            _ => None,
        },
        Value::Object(_) => None,
    }
}

fn js_number_string(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    if t.eq_ignore_ascii_case("infinity") || t.eq_ignore_ascii_case("inf") {
        return Some(f64::INFINITY);
    }
    if t.eq_ignore_ascii_case("nan") {
        return Some(f64::NAN);
    }

    // `Number('0x10')`, `Number('0b10')`, `Number('0o10')` are valid in JS.
    let (negative, rest) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => match t.strip_prefix('+') {
            Some(rest) => (false, rest),
            None => (false, t),
        },
    };
    let radix_parsed = rest
        .strip_prefix("0x")
        .or_else(|| rest.strip_prefix("0X"))
        .and_then(|digits| u128::from_str_radix(digits, 16).ok())
        .or_else(|| {
            rest.strip_prefix("0b")
                .or_else(|| rest.strip_prefix("0B"))
                .and_then(|digits| u128::from_str_radix(digits, 2).ok())
        })
        .or_else(|| {
            rest.strip_prefix("0o")
                .or_else(|| rest.strip_prefix("0O"))
                .and_then(|digits| u128::from_str_radix(digits, 8).ok())
        });

    let value = match radix_parsed {
        Some(n) => n as f64,
        None => t.parse::<f64>().ok()?,
    };
    Some(if negative { -value } else { value })
}

/// `String(v)` for the JSON kinds used by `validateAudience` and
/// `parseFutureExpiry`.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null | Value::Object(_) | Value::Array(_) => String::new(),
                _ => js_string(item),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// Current time in JavaScript `Date.now()` milliseconds.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// Format milliseconds since the epoch as `new Date(ms).toISOString()`.
fn iso_from_ms(ms: i64) -> String {
    let datetime = time::OffsetDateTime::UNIX_EPOCH + time::Duration::milliseconds(ms);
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

/// Parse the ISO-8601 forms accepted by `Date.parse` that real clients send:
/// `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SS[.fff][Z|±HH:MM]` (with `T` optionally a
/// space). Built from `time` constructors so no extra crate features are
/// required.
fn iso_to_ms(input: &str) -> Option<i64> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }

    // Split off a trailing timezone designator.
    let (body, offset_secs) = if let Some(body) = s.strip_suffix('Z').or_else(|| s.strip_suffix('z')) {
        (body, 0i64)
    } else {
        let bytes = s.as_bytes();
        let mut found = None;
        for &pos in &[bytes.len().saturating_sub(6), bytes.len().saturating_sub(5)] {
            if pos >= 10 && pos < bytes.len() && (bytes[pos] == b'+' || bytes[pos] == b'-') {
                let sign = if bytes[pos] == b'-' { -1 } else { 1 };
                let tail = &s[pos + 1..];
                let mut pieces = tail.split(':');
                let hours: i64 = pieces.next()?.parse().ok()?;
                let minutes: i64 = pieces.next().unwrap_or("0").parse().ok()?;
                if pieces.next().is_some() || hours > 23 || minutes > 59 {
                    return None;
                }
                found = Some((&s[..pos], sign * (hours * 3600 + minutes * 60)));
                break;
            }
        }
        found?
    };

    let body = body.trim();
    let (date_part, time_part) = match body.find(|c| matches!(c, 'T' | 't' | ' ')) {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };

    let mut date_parts = date_part.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month: u8 = date_parts.next()?.parse().ok()?;
    let day: u8 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(month).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;

    let (hour, minute, second, fraction) = match time_part {
        None => (0u8, 0u8, 0u8, 0u16),
        Some(raw) => {
            let raw = raw.trim();
            let (clock, fraction) = match raw.split_once('.') {
                Some((clock, fraction)) => {
                    // JS truncates sub-millisecond digits to three places.
                    let digits: String = fraction
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .take(3)
                        .collect();
                    let ms = if digits.is_empty() {
                        0u16
                    } else {
                        format!("{digits:0<3}").parse::<u16>().ok()?
                    };
                    (clock, ms)
                }
                None => (raw, 0u16),
            };
            let mut clock_parts = clock.split(':');
            let hour: u8 = clock_parts.next()?.parse().ok()?;
            let minute: u8 = clock_parts.next()?.parse().ok()?;
            let second: u8 = clock_parts.next().unwrap_or("0").parse().ok()?;
            if clock_parts.next().is_some() {
                return None;
            }
            (hour, minute, second, fraction)
        }
    };

    let clock = time::Time::from_hms_milli(hour, minute, second, fraction).ok()?;
    let local = time::OffsetDateTime::new_utc(date, clock);
    let utc_nanos = local.unix_timestamp_nanos() - (offset_secs as i128) * 1_000_000_000;
    Some((utc_nanos / 1_000_000) as i64)
}

/// `asString(v, field, { required, max, trim: true })`.
pub fn as_string(v: &Value, field: &str, required: bool, max: Option<u64>) -> ApiResult<Option<String>> {
    if is_absent(v) {
        return if required {
            Err(ApiError::validation(format!("{field} is required")))
        } else {
            Ok(None)
        };
    }
    let raw = match v {
        Value::String(s) => s,
        _ => return Err(ApiError::validation(format!("{field} must be a string"))),
    };
    let trimmed = raw.trim();
    if required && trimmed.is_empty() {
        return Err(ApiError::validation(format!("{field} is required")));
    }
    if let Some(max) = max {
        if js_length(trimmed) > max {
            return Err(ApiError::validation_details(
                format!("{field} exceeds maximum length"),
                max,
            ));
        }
    }
    Ok(Some(trimmed.to_string()))
}

/// `normalizeEmail(v, { required })`.
pub fn normalize_email(v: &Value, required: bool) -> ApiResult<Option<String>> {
    let Some(s) = as_string(v, "email", required, Some(LIMITS.email))? else {
        return Ok(None);
    };
    let normalized = s.to_lowercase();
    if !email_format_valid(&normalized) {
        return Err(ApiError::validation("email is invalid"));
    }
    Ok(Some(normalized))
}

/// `validatePassword(v, { required })`. Passwords are never trimmed or
/// normalized, and there is no complexity rule.
pub fn validate_password(v: &Value, required: bool) -> ApiResult<Option<String>> {
    if is_absent(v) {
        return if required {
            Err(ApiError::validation("password is required"))
        } else {
            Ok(None)
        };
    }
    let Value::String(password) = v else {
        return Err(ApiError::validation("password must be a string"));
    };
    let length = js_length(password);
    if length < LIMITS.passwordMin {
        return Err(ApiError::validation(format!(
            "password must be at least {} characters",
            LIMITS.passwordMin
        )));
    }
    if length > LIMITS.passwordMax {
        return Err(ApiError::validation("password exceeds maximum length"));
    }
    Ok(Some(password.clone()))
}

/// `toFiniteNumber(v, field)`. Numeric strings (and JS-coercible numbers) are
/// accepted; `Infinity`, `NaN` and non-numeric values are rejected.
pub fn to_finite_number(v: &Value, field: &str) -> ApiResult<Option<f64>> {
    if is_absent(v) {
        return Ok(None);
    }
    match js_number(v) {
        Some(n) if n.is_finite() => Ok(Some(n)),
        _ => Err(ApiError::validation(format!("{field} must be a finite number"))),
    }
}

/// `validateLatitude(v, { required })`.
pub fn validate_latitude(v: &Value, required: bool) -> ApiResult<Option<f64>> {
    let Some(n) = to_finite_number(v, "latitude")? else {
        return if required {
            Err(ApiError::validation("latitude is required"))
        } else {
            Ok(None)
        };
    };
    if !(-90.0..=90.0).contains(&n) {
        return Err(ApiError::validation("latitude must be between -90 and 90"));
    }
    Ok(Some(n))
}

/// `validateLongitude(v, { required })`.
pub fn validate_longitude(v: &Value, required: bool) -> ApiResult<Option<f64>> {
    let Some(n) = to_finite_number(v, "longitude")? else {
        return if required {
            Err(ApiError::validation("longitude is required"))
        } else {
            Ok(None)
        };
    };
    if !(-180.0..=180.0).contains(&n) {
        return Err(ApiError::validation("longitude must be between -180 and 180"));
    }
    Ok(Some(n))
}

/// `validateAccuracy(v)`.
pub fn validate_accuracy(v: &Value) -> ApiResult<Option<f64>> {
    if is_absent(v) {
        return Ok(None);
    }
    let Some(n) = to_finite_number(v, "accuracy")? else {
        return Ok(None);
    };
    if n <= 0.0 {
        return Err(ApiError::validation("accuracy must be positive"));
    }
    if n > LIMITS.accuracyMaxMeters as f64 {
        return Err(ApiError::validation("accuracy exceeds maximum"));
    }
    Ok(Some(n))
}

/// `validateAudience(v, { allowNone, required })`.
pub fn validate_audience(v: &Value, allow_none: bool, required: bool) -> ApiResult<Option<String>> {
    if is_absent(v) {
        return if required {
            Err(ApiError::validation("audience is required"))
        } else {
            Ok(None)
        };
    }
    let audience = js_string(v).trim().to_lowercase();
    if !AUDIENCES.contains(&audience.as_str()) || (!allow_none && audience == "none") {
        return Err(ApiError::validation("audience is invalid"));
    }
    Ok(Some(audience))
}

/// `parseFutureExpiry({ expiresAt, durationMinutes }, { required, maxDays })`.
/// Returns the normalized `toISOString()` value, or `None` when no expiry was
/// supplied and none was required.
pub fn parse_future_expiry(
    expires_at: &Value,
    duration_minutes: &Value,
    required: bool,
    max_days: u64,
) -> ApiResult<Option<String>> {
    let now = now_ms();
    let max_ms = (max_days as i64) * 24 * 60 * 60 * 1000;

    if !is_absent(expires_at) {
        let raw = js_string(expires_at);
        let Some(ms) = iso_to_ms(raw.trim()) else {
            return Err(ApiError::validation("expiresAt must be a valid UTC/ISO timestamp"));
        };
        if ms <= now {
            return Err(ApiError::validation("expiresAt must be in the future"));
        }
        if ms - now > max_ms {
            return Err(ApiError::validation("expiresAt exceeds maximum duration"));
        }
        return Ok(Some(iso_from_ms(ms)));
    }

    if !is_absent(duration_minutes) {
        let Some(mins) = js_number(duration_minutes) else {
            return Err(ApiError::validation("durationMinutes must be a positive integer"));
        };
        if !mins.is_finite() || !mins.fract().eq(&0.0) || mins <= 0.0 {
            return Err(ApiError::validation("durationMinutes must be a positive integer"));
        }
        if mins > (max_days as f64) * 24.0 * 60.0 {
            return Err(ApiError::validation("durationMinutes exceeds maximum duration"));
        }
        return Ok(Some(iso_from_ms(now + (mins * 60.0 * 1000.0) as i64)));
    }

    if required {
        return Err(ApiError::validation("expiry is required"));
    }
    Ok(None)
}

/// `validateBool(v, field, def)`. `None` stands in for JS `undefined`.
pub fn validate_bool(v: &Value, field: &str, default: Option<bool>) -> ApiResult<Option<bool>> {
    if matches!(v, Value::Null) {
        return Ok(default);
    }
    match v {
        Value::Bool(b) => Ok(Some(*b)),
        Value::Number(n) if n.as_f64() == Some(1.0) => Ok(Some(true)),
        Value::Number(n) if n.as_f64() == Some(0.0) => Ok(Some(false)),
        Value::String(s) if s == "1" || s == "true" => Ok(Some(true)),
        Value::String(s) if s == "0" || s == "false" => Ok(Some(false)),
        _ => Err(ApiError::validation(format!("{field} must be boolean"))),
    }
}

/// `validateId(v, field)`. Returns an `i64` suitable for SQL binding.
pub fn validate_id(v: &Value, field: &str) -> ApiResult<i64> {
    let n = to_finite_number(v, field)?;
    match n {
        Some(n) if n.fract() == 0.0 && n > 0.0 && n <= i64::MAX as f64 => Ok(n as i64),
        _ => Err(ApiError::validation(format!("{field} is invalid"))),
    }
}

// --- GeoJSON boundary validation (validateGeoJson and its helpers) ---------

#[allow(dead_code)] // GeoJSON boundary validation ported for parity; seed checks live in db.rs
fn is_lng_lat_pair(value: &Value) -> bool {
    let Some(pair) = value.as_array() else {
        return false;
    };
    if pair.len() < 2 {
        return false;
    }
    let (Some(lng), Some(lat)) = (js_number(&pair[0]), js_number(&pair[1])) else {
        return false;
    };
    lng.is_finite()
        && lat.is_finite()
        && (-180.0..=180.0).contains(&lng)
        && (-90.0..=90.0).contains(&lat)
}

#[allow(dead_code)]
fn validate_ring(ring: &Value, path: &str) -> ApiResult<()> {
    let Some(positions) = ring.as_array() else {
        return Err(ApiError::validation(format!(
            "GeoJSON {path} must have >= 4 positions"
        )));
    };
    if positions.len() < 4 {
        return Err(ApiError::validation(format!(
            "GeoJSON {path} must have >= 4 positions"
        )));
    }
    for (index, point) in positions.iter().enumerate() {
        if !is_lng_lat_pair(point) {
            return Err(ApiError::validation(format!(
                "GeoJSON {path}[{index}] must be [lng,lat]"
            )));
        }
    }
    let first = &positions[0];
    let last = &positions[positions.len() - 1];
    let (Some(a), Some(b)) = (first.as_array(), last.as_array()) else {
        return Err(ApiError::validation(format!("GeoJSON {path} must be closed")));
    };
    if js_number(&a[0]) != js_number(&b[0]) || js_number(&a[1]) != js_number(&b[1]) {
        return Err(ApiError::validation(format!("GeoJSON {path} must be closed")));
    }
    Ok(())
}

#[allow(dead_code)]
fn validate_polygon_coords(coords: &Value, path: &str) -> ApiResult<()> {
    let Some(rings) = coords.as_array() else {
        return Err(ApiError::validation(format!(
            "GeoJSON {path} must be a non-empty array"
        )));
    };
    if rings.is_empty() {
        return Err(ApiError::validation(format!(
            "GeoJSON {path} must be a non-empty array"
        )));
    }
    for (index, ring) in rings.iter().enumerate() {
        validate_ring(ring, &format!("{path}[{index}]"))?;
    }
    Ok(())
}

/// `validateGeoJson(v, { required })`, returning the compact JSON string the
/// Node implementation stores in the database.
#[allow(dead_code)]
pub fn validate_geojson(v: &Value, required: bool) -> ApiResult<Option<String>> {
    if is_absent(v) {
        return if required {
            Err(ApiError::validation("boundary is required"))
        } else {
            Ok(None)
        };
    }

    let mut original: Option<Value> = None;
    let mut obj = v.clone();
    if let Value::String(text) = v {
        if text.as_bytes().len() as u64 > LIMITS.geoJsonMaxBytes {
            return Err(ApiError::validation("boundary GeoJSON is too large"));
        }
        obj = serde_json::from_str(text)
            .map_err(|_| ApiError::validation("boundary must be valid GeoJSON"))?;
        original = Some(v.clone());
    }

    if matches!(obj, Value::Null) {
        return Err(ApiError::validation(
            "boundary must be GeoJSON Polygon or MultiPolygon",
        ));
    }
    let Some(object) = obj.as_object() else {
        return Err(ApiError::validation(
            "boundary must be GeoJSON Polygon or MultiPolygon",
        ));
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    let geometry = if kind == "Feature" && object.contains_key("geometry") {
        Some(object["geometry"].clone())
    } else {
        None
    };
    let is_feature = geometry.is_some();
    if let Some(geometry) = geometry {
        obj = geometry;
    }

    let Some(object) = obj.as_object() else {
        return Err(ApiError::validation(
            "boundary must be GeoJSON Polygon or MultiPolygon",
        ));
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if kind != "Polygon" && kind != "MultiPolygon" {
        return Err(ApiError::validation(
            "boundary must be GeoJSON Polygon or MultiPolygon",
        ));
    }

    let Some(coords) = object.get("coordinates") else {
        return Err(ApiError::validation("GeoJSON coordinates must be a non-empty array"));
    };
    if kind == "Polygon" {
        validate_polygon_coords(coords, "coordinates")?;
    } else {
        let Some(polygons) = coords.as_array() else {
            return Err(ApiError::validation("GeoJSON MultiPolygon coordinates required"));
        };
        if polygons.is_empty() {
            return Err(ApiError::validation("GeoJSON MultiPolygon coordinates required"));
        }
        for (index, polygon) in polygons.iter().enumerate() {
            validate_polygon_coords(polygon, &format!("coordinates[{index}]"))?;
        }
    }

    let stored = if is_feature {
        original.unwrap_or_else(|| v.clone())
    } else {
        let mut map = serde_json::Map::new();
        map.insert("type".to_string(), Value::String(kind.to_string()));
        map.insert("coordinates".to_string(), coords.clone());
        Value::Object(map)
    };
    Ok(Some(
        serde_json::to_string(&stored).unwrap_or_else(|_| "{}".to_string()),
    ))
}

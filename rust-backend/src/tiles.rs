//! Base-map tile provider registry, ported from `src/config/mapTiles.js`.
//!
//! Only providers whose usage policies are compatible with this application are
//! listed by default. The map is an interactive, low-volume campus map: it must
//! not bulk-download tiles, prefetch tiles, or hide/alter attribution.

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};
use tracing::warn;

const DEFAULT_PROVIDER_ID: &str = "osm-standard";
const DEFAULT_REFERRER_POLICY: &str = "strict-origin-when-cross-origin";
const DEFAULT_ERROR_THRESHOLD: i64 = 6;
const DEFAULT_MAX_ZOOM: i64 = 19;

const OSM_ATTRIBUTION: &str =
    "&copy; <a href=\"https://www.openstreetmap.org/copyright\" target=\"_blank\" rel=\"noopener\">OpenStreetMap</a> contributors";

#[derive(Clone, Debug)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub url_template: String,
    pub attribution: String,
    pub min_zoom: i64,
    pub max_zoom: i64,
    pub policy_url: String,
    pub policy_summary: String,
    pub requires_referer: bool,
}

#[derive(Clone, Debug)]
pub struct TileConfig {
    pub default_provider_id: String,
    pub providers: Vec<Provider>,
    pub referrer_policy: String,
    pub error_threshold: i64,
    pub offline_fallback: bool,
}

/// Mirrors `envValue` in mapTiles.js: unset, null and empty values use `fallback`.
fn env_value(name: &str, fallback: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => fallback.to_string(),
    }
}

/// Mirrors `normalizeId`: trim then lowercase.
fn normalize_id(value: &str) -> String {
    value.trim().to_lowercase()
}

/// JavaScript-like `String(value)` for the JSON types we accept from config.
fn value_to_string(value: Option<&Value>) -> String {
    match value {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// Mirrors `parseInteger`: empty uses the fallback; otherwise the value must be
/// an integer within `[min, max]` or validation fails.
fn parse_integer(value: &str, fallback: i64, min: i64, max: i64, label: &str) -> Result<i64> {
    if value.is_empty() {
        return Ok(fallback);
    }
    let message = || anyhow!("{} must be an integer between {} and {}.", label, min, max);
    let trimmed = value.trim();
    // Number("   ") is 0 in JS, so whitespace-only values are not a parse error.
    let number = if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().map_err(|_| message())?
    };
    if !number.is_finite() || number.fract() != 0.0 || number < min as f64 || number > max as f64 {
        return Err(message());
    }
    Ok(number as i64)
}

fn parse_integer_value(
    value: Option<&Value>,
    fallback: i64,
    min: i64,
    max: i64,
    label: &str,
) -> Result<i64> {
    parse_integer(&value_to_string(value), fallback, min, max, label)
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$` (the id is already lowercased by `normalize_id`).
fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let is_alnum = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    is_alnum(&bytes[0])
        && bytes[1..]
            .iter()
            .all(|b| is_alnum(b) || *b == b'.' || *b == b'_' || *b == b'-')
}

/// Mirrors `isAllowedTemplate`: HTTPS anywhere, or plain HTTP for localhost only.
fn is_allowed_template(url_template: &str) -> bool {
    let lower = url_template.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return true;
    }
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    let after_host = rest
        .strip_prefix("localhost")
        .or_else(|| rest.strip_prefix("127.0.0.1"));
    let Some(after_host) = after_host else {
        return false;
    };
    if after_host.starts_with('/') {
        return true;
    }
    if let Some(port) = after_host
        .strip_prefix(':')
        .and_then(|rest| rest.split_once('/').map(|(port, _)| port))
    {
        return !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn builtin_provider(id: &str) -> Value {
    match id {
        "osm-de" => json!({
            "id": "osm-de",
            "label": "OpenStreetMap Germany",
            "urlTemplate": "https://tile.openstreetmap.de/{z}/{x}/{y}.png",
            "attribution": OSM_ATTRIBUTION,
            "minZoom": 0,
            "maxZoom": 19,
            "policyUrl": "https://www.openstreetmap.de/germanstyle/",
            "policySummary": "Non-commercial embedding with per-IP rate limiting. Keep attribution visible and avoid bulk or automated tile requests.",
            "requiresReferer": false,
        }),
        _ => json!({
            "id": "osm-standard",
            "label": "OpenStreetMap Standard",
            "urlTemplate": "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
            "attribution": OSM_ATTRIBUTION,
            "minZoom": 0,
            "maxZoom": 19,
            "policyUrl": "https://operations.osmfoundation.org/policies/tiles/",
            "policySummary": "Best-effort interactive use only. Requires a valid browser Referer and visible attribution. No bulk download, offline prefetching, or cache busting.",
            "requiresReferer": true,
        }),
    }
}

/// Built-ins in insertion order (osm-standard, then osm-de).
fn builtin_providers() -> Vec<(String, Value)> {
    vec![
        (DEFAULT_PROVIDER_ID.to_string(), builtin_provider(DEFAULT_PROVIDER_ID)),
        ("osm-de".to_string(), builtin_provider("osm-de")),
    ]
}

fn inputs_get<'a>(inputs: &'a [(String, Value)], id: &str) -> Option<&'a Value> {
    inputs.iter().find(|(key, _)| key == id).map(|(_, value)| value)
}

fn inputs_set(inputs: &mut Vec<(String, Value)>, id: &str, value: Value) {
    if let Some(entry) = inputs.iter_mut().find(|(key, _)| key == id) {
        entry.1 = value;
    } else {
        inputs.push((id.to_string(), value));
    }
}

/// Mirrors `mergeProviderInputs`: built-ins first, then `TILE_PROVIDERS_JSON`
/// merged over them by id. Invalid JSON and structurally invalid entries are
/// startup errors; individual providers failing validation are skipped later.
fn merge_provider_inputs() -> Result<Vec<(String, Value)>> {
    let mut inputs = builtin_providers();
    let raw_providers = env_value("TILE_PROVIDERS_JSON", "");
    if raw_providers.is_empty() {
        return Ok(inputs);
    }

    let parsed: Value = serde_json::from_str(&raw_providers)
        .map_err(|err| anyhow!("TILE_PROVIDERS_JSON is not valid JSON: {}", err))?;

    let entries: Vec<(Option<String>, Value)> = if let Some(array) = parsed.as_array() {
        array
            .iter()
            .map(|provider| {
                let key = provider
                    .as_object()
                    .and_then(|object| object.get("id"))
                    .map(|id| value_to_string(Some(id)));
                (key, provider.clone())
            })
            .collect()
    } else if let Some(object) = parsed.as_object() {
        object
            .iter()
            .map(|(key, value)| (Some(key.clone()), value.clone()))
            .collect()
    } else {
        return Err(anyhow!("TILE_PROVIDERS_JSON must be a JSON object or array."));
    };

    for (key, value) in entries {
        let mut input = value;
        if !input.is_object() {
            return Err(anyhow!("TILE_PROVIDERS_JSON entries must be objects."));
        }

        let has_id = input
            .get("id")
            .map(|id| !value_to_string(Some(id)).is_empty())
            .unwrap_or(false);
        if let Some(key) = key.filter(|key| !key.is_empty()).filter(|_| !has_id) {
            input
                .as_object_mut()
                .expect("checked object above")
                .insert("id".to_string(), Value::String(key));
        }

        let id = normalize_id(&value_to_string(input.get("id")));
        if id.is_empty() {
            return Err(anyhow!("TILE_PROVIDERS_JSON entry is missing id."));
        }

        let mut merged = match inputs_get(&inputs, &id) {
            Some(existing) => {
                let mut object = existing.as_object().cloned().unwrap_or_default();
                if let Some(input) = input.as_object() {
                    for (field, value) in input {
                        object.insert(field.clone(), value.clone());
                    }
                }
                Value::Object(object)
            }
            None => input,
        };
        merged
            .as_object_mut()
            .expect("merged from objects")
            .insert("id".to_string(), Value::String(id.clone()));
        inputs_set(&mut inputs, &id, merged);
    }

    Ok(inputs)
}

/// Mirrors `applyDefaultOverrides`: the env overrides apply only to the selected
/// default provider, never to other providers.
fn apply_default_overrides(inputs: &mut Vec<(String, Value)>, default_id: &str) {
    let mut overrides = Map::new();
    let url_template = env_value("TILE_URL_TEMPLATE", "");
    let attribution = env_value("TILE_ATTRIBUTION", "");
    let min_zoom = env_value("TILE_MIN_ZOOM", "");
    let max_zoom = env_value("TILE_MAX_ZOOM", "");
    if !url_template.is_empty() {
        overrides.insert("urlTemplate".to_string(), Value::String(url_template));
    }
    if !attribution.is_empty() {
        overrides.insert("attribution".to_string(), Value::String(attribution));
    }
    if !min_zoom.is_empty() {
        overrides.insert("minZoom".to_string(), Value::String(min_zoom));
    }
    if !max_zoom.is_empty() {
        overrides.insert("maxZoom".to_string(), Value::String(max_zoom));
    }
    if overrides.is_empty() {
        return;
    }

    let Some(current) = inputs_get(inputs, default_id).cloned() else {
        return;
    };
    let mut merged = current.as_object().cloned().unwrap_or_default();
    for (field, value) in overrides {
        merged.insert(field, value);
    }
    inputs_set(inputs, default_id, Value::Object(merged));
}

/// Mirrors `validateProvider`, including all of its error messages.
fn validate_provider(raw: &Value, source: &str) -> Result<Provider> {
    let Some(object) = raw.as_object() else {
        return Err(anyhow!("Tile provider from {} must be an object.", source));
    };

    let raw_id = value_to_string(object.get("id"));
    let id = normalize_id(&raw_id);
    if !valid_id(&id) {
        return Err(anyhow!(
            "Tile provider from {} has an invalid id: {}",
            source,
            raw_id
        ));
    }

    let primary_url = value_to_string(object.get("urlTemplate"));
    let fallback_url = value_to_string(object.get("url"));
    let url_template = if primary_url.is_empty() {
        fallback_url
    } else {
        primary_url
    }
    .trim()
    .to_string();
    if url_template.is_empty() {
        return Err(anyhow!("Tile provider \"{}\" is missing urlTemplate.", id));
    }
    if url_template.contains("{s}") {
        return Err(anyhow!(
            "Tile provider \"{}\" must not use the legacy {{s}} subdomain token.",
            id
        ));
    }
    if !is_allowed_template(&url_template) {
        return Err(anyhow!(
            "Tile provider \"{}\" must use HTTPS (HTTP is allowed only for localhost).",
            id
        ));
    }
    for token in ["{z}", "{x}", "{y}"] {
        if !url_template.contains(token) {
            return Err(anyhow!(
                "Tile provider \"{}\" urlTemplate is missing {}.",
                id,
                token
            ));
        }
    }

    let attribution = value_to_string(object.get("attribution")).trim().to_string();
    if attribution.is_empty() {
        return Err(anyhow!("Tile provider \"{}\" must include attribution.", id));
    }

    let min_zoom = parse_integer_value(
        object.get("minZoom"),
        0,
        0,
        22,
        &format!("{}.minZoom", id),
    )?;
    let max_zoom = parse_integer_value(
        object.get("maxZoom"),
        DEFAULT_MAX_ZOOM,
        min_zoom,
        24,
        &format!("{}.maxZoom", id),
    )?;

    let policy_url = value_to_string(object.get("policyUrl")).trim().to_string();
    if !policy_url.is_empty() && !policy_url.to_ascii_lowercase().starts_with("https://") {
        return Err(anyhow!(
            "Tile provider \"{}\" policyUrl must use HTTPS.",
            id
        ));
    }

    let label = value_to_string(object.get("label")).trim().to_string();
    let label = if label.is_empty() { id.clone() } else { label };
    let policy_summary = value_to_string(object.get("policySummary"))
        .trim()
        .to_string();
    let requires_referer = matches!(object.get("requiresReferer"), Some(Value::Bool(true)));

    Ok(Provider {
        id,
        label,
        url_template,
        attribution,
        min_zoom,
        max_zoom,
        policy_url,
        policy_summary,
        requires_referer,
    })
}

impl TileConfig {
    /// Mirrors `buildTileConfig(process.env)`.
    pub fn build_from_env() -> Result<Self> {
        let mut inputs = merge_provider_inputs()?;

        let mut default_id = normalize_id(&env_value("TILE_PROVIDER", DEFAULT_PROVIDER_ID));
        if inputs_get(&inputs, &default_id).is_none() {
            let fallback_id = if inputs_get(&inputs, DEFAULT_PROVIDER_ID).is_some() {
                DEFAULT_PROVIDER_ID.to_string()
            } else {
                inputs
                    .first()
                    .map(|(key, _)| key.clone())
                    .unwrap_or_else(|| DEFAULT_PROVIDER_ID.to_string())
            };
            warn!(
                "[map-tiles] Unknown TILE_PROVIDER \"{}\"; using \"{}\".",
                default_id, fallback_id
            );
            default_id = fallback_id;
        }

        apply_default_overrides(&mut inputs, &default_id);

        let mut providers = Vec::new();
        for (id, raw) in &inputs {
            let mut raw = raw.clone();
            if let Some(object) = raw.as_object_mut() {
                object.insert("id".to_string(), Value::String(id.clone()));
            }
            match validate_provider(&raw, "configuration") {
                Ok(provider) => providers.push(provider),
                Err(err) => warn!("[map-tiles] {}", err),
            }
        }

        if providers.is_empty() {
            providers.push(validate_provider(
                &builtin_provider(DEFAULT_PROVIDER_ID),
                "built-in",
            )?);
        }

        let selected_id = providers
            .iter()
            .find(|provider| provider.id == default_id)
            .map(|provider| provider.id.clone())
            .unwrap_or_else(|| providers[0].id.clone());

        let error_threshold = parse_integer(
            &env_value(
                "TILE_ERROR_THRESHOLD",
                &DEFAULT_ERROR_THRESHOLD.to_string(),
            ),
            DEFAULT_ERROR_THRESHOLD,
            1,
            50,
            "TILE_ERROR_THRESHOLD",
        )?;

        Ok(Self {
            default_provider_id: selected_id,
            providers,
            referrer_policy: DEFAULT_REFERRER_POLICY.to_string(),
            error_threshold,
            offline_fallback: true,
        })
    }

    /// Mirrors `toPublicTileConfig`, with keys inserted in the exact Node order.
    /// Note: emitting that order verbatim requires serde_json's `preserve_order`
    /// feature; without it a `Map` is backed by a `BTreeMap` and serialises sorted.
    pub fn to_public(&self) -> Value {
        let mut root = Map::new();
        root.insert(
            "defaultProvider".to_string(),
            Value::String(self.default_provider_id.clone()),
        );
        root.insert(
            "referrerPolicy".to_string(),
            Value::String(self.referrer_policy.clone()),
        );
        root.insert(
            "errorThreshold".to_string(),
            Value::Number(self.error_threshold.into()),
        );
        root.insert(
            "offlineFallback".to_string(),
            Value::Bool(self.offline_fallback),
        );

        let providers: Vec<Value> = self
            .providers
            .iter()
            .map(|provider| {
                let mut map = Map::new();
                map.insert("id".to_string(), Value::String(provider.id.clone()));
                map.insert("label".to_string(), Value::String(provider.label.clone()));
                map.insert(
                    "urlTemplate".to_string(),
                    Value::String(provider.url_template.clone()),
                );
                map.insert(
                    "attribution".to_string(),
                    Value::String(provider.attribution.clone()),
                );
                map.insert(
                    "minZoom".to_string(),
                    Value::Number(provider.min_zoom.into()),
                );
                map.insert(
                    "maxZoom".to_string(),
                    Value::Number(provider.max_zoom.into()),
                );
                map.insert(
                    "policyUrl".to_string(),
                    Value::String(provider.policy_url.clone()),
                );
                map.insert(
                    "policySummary".to_string(),
                    Value::String(provider.policy_summary.clone()),
                );
                map.insert(
                    "requiresReferer".to_string(),
                    Value::Bool(provider.requires_referer),
                );
                Value::Object(map)
            })
            .collect();
        root.insert("providers".to_string(), Value::Array(providers));

        Value::Object(root)
    }
}

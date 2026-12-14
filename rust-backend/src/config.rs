//! Runtime configuration, ported from `src/config/env.js`.

use std::path::{Component, Path, PathBuf};

use anyhow::Result;
use tracing::warn;

use crate::tiles::TileConfig;

#[derive(Clone, Debug)]
// base_url/session_secret are parsed for .env parity with Node; the Rust
// session tokens are random (config.rs load) so the secret is not read yet.
#[allow(dead_code)]
pub struct Config {
    /// Repo root (parent of `rust-backend`).
    pub root: PathBuf,
    pub node_env: String,
    pub port: u16,
    pub host: String,
    pub base_url: String,
    pub app_name: String,
    pub session_secret: String,
    pub database_path: PathBuf,
    pub session_db_path: PathBuf,
    pub trust_proxy: bool,
    pub cors_origins: Vec<String>,
    pub cookie_same_site: String,
    pub cookie_secure: bool,
    pub cookie_domain: Option<String>,
    pub session_cookie_name: String,
    pub stale_sweep_ms: u64,
    pub registration_enabled: bool,
    pub admin_bootstrap_email: String,
    pub admin_bootstrap_password: String,
    pub tiles: TileConfig,
}

/// Mirrors `env(name, fallback)` in env.js: unset and empty both use `fallback`.
fn env(name: &str, fallback: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => fallback.to_string(),
    }
}

/// Lexical equivalent of Node's `path.resolve`: absolute paths stay absolute,
/// relative paths are joined onto `root`, and `.`/`..` are collapsed.
fn resolve_path(root: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };

    let mut result = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

impl Config {
    pub fn load() -> Result<Self> {
        let _ = dotenvy::dotenv().ok();

        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());

        let node_env = env("NODE_ENV", "development");
        let port = env("PORT", "3000").trim().parse::<u16>().unwrap_or(3000);
        let host = env("HOST", "127.0.0.1");
        let base_url = env("BASE_URL", "http://localhost:3000");
        let app_name = env("APP_NAME", "IIUC Live Campus Map");

        let session_secret = env("SESSION_SECRET", "dev-insecure-secret-change-me");
        if node_env == "production" && session_secret == "dev-insecure-secret-change-me" {
            warn!(
                "[config] SESSION_SECRET is unset or still the development default; \
                 set a strong SESSION_SECRET before running in production."
            );
        }

        let database_path = resolve_path(&root, &env("DATABASE_PATH", "./data/app.db"));
        let session_db_path = resolve_path(&root, &env("SESSION_DB_PATH", "./data/sessions.db"));
        let trust_proxy = env("TRUST_PROXY", "0") == "1";

        // CORS_ORIGINS wins over CORS_ORIGIN; comma-split, trim, drop blanks.
        let cors_origin_fallback = env("CORS_ORIGIN", "http://localhost:3000");
        let origins_raw = env("CORS_ORIGINS", &cors_origin_fallback);
        let mut cors_origins: Vec<String> = origins_raw
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect();
        if cors_origins.is_empty() {
            cors_origins.push("http://localhost:3000".to_string());
        }

        let same_site_raw = env("COOKIE_SAMESITE", "lax").to_lowercase();
        let cookie_same_site = if matches!(same_site_raw.as_str(), "lax" | "strict" | "none") {
            same_site_raw
        } else {
            "lax".to_string()
        };

        let cookie_secure_raw = env("COOKIE_SECURE", "").to_lowercase();
        let cookie_secure = if cookie_secure_raw.is_empty() {
            cookie_same_site == "none" || node_env == "production"
        } else {
            matches!(cookie_secure_raw.as_str(), "1" | "true" | "yes")
        };

        let session_cookie_name = env("SESSION_COOKIE_NAME", "connect.sid");
        let cookie_domain = {
            let domain = env("COOKIE_DOMAIN", "");
            if domain.is_empty() {
                None
            } else {
                Some(domain)
            }
        };

        // `Number(...) || 30000`: zero and unparsable values fall back.
        let stale_sweep_ms = match env("STALE_SWEEP_MS", "30000").trim().parse::<u64>() {
            Ok(value) if value != 0 => value,
            _ => 30000,
        };

        // env.js uses `=== '1'` with a default of '1' for unset/empty.
        let registration_enabled = env("REGISTRATION_ENABLED", "1") == "1";
        let admin_bootstrap_email = env("ADMIN_BOOTSTRAP_EMAIL", "");
        let admin_bootstrap_password = env("ADMIN_BOOTSTRAP_PASSWORD", "");

        let tiles = TileConfig::build_from_env()?;

        Ok(Self {
            root,
            node_env,
            port,
            host,
            base_url,
            app_name,
            session_secret,
            database_path,
            session_db_path,
            trust_proxy,
            cors_origins,
            cookie_same_site,
            cookie_secure,
            cookie_domain,
            session_cookie_name,
            stale_sweep_ms,
            registration_enabled,
            admin_bootstrap_email,
            admin_bootstrap_password,
            tiles,
        })
    }
}

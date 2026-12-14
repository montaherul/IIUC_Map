//! Shared application state, used by both axum handlers and socketioxide handlers.

use std::sync::Arc;

use serde_json::Value;
use socketioxide::SocketIo;
use sqlx::sqlite::SqlitePool;

use crate::config::Config;

/// Internal events emitted by REST handlers and consumed by the realtime layer.
/// Decouples Phase 4 REST routes from the socketioxide API (Phase 5).
#[derive(Clone, Debug)]
pub enum ServerEvent {
    LocationRemoved {
        user_id: i64,
        reason: Option<String>,
    },
    LocationUpdated {
        payload: Value,
        audience: String,
        viewer_ids: Vec<i64>,
    },
    MarkerCreated(Value),
    MarkerUpdated(Value),
    MarkerDeleted(i64),
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    /// Main application database (`DATABASE_PATH`, normally `data/app.db`).
    pub db: SqlitePool,
    /// Separate session database (`SESSION_DB_PATH`, normally `data/sessions.db`).
    pub session_db: SqlitePool,
    /// Socket.IO server, initialised after the Tower layer is built.
    pub io: Arc<std::sync::OnceLock<SocketIo>>,
    /// Internal bridge from REST writes to realtime broadcasts.
    pub events: tokio::sync::broadcast::Sender<ServerEvent>,
}

impl AppState {
    pub fn emit(&self, event: ServerEvent) {
        // A closed channel simply means no socket clients are subscribed yet.
        let _ = self.events.send(event);
    }
}

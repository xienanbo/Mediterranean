//! Local Git repository models.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitRepo {
    pub id: String,
    /// Display name and unique identifier, e.g. `gateway`.
    pub name: String,
    /// Absolute local repository path.
    pub path: String,
    /// Service name used to match Jenkins jobs (defaults to `name`).
    pub service: String,
    pub remote: String,
    pub created_at: i64,
    pub last_fetch_at: Option<i64>,
    pub last_fetch_ok: Option<bool>,
    pub last_fetch_error: Option<String>,
}

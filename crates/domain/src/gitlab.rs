//! GitLab account model: credentials live in the vault, configuration in SQLite.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLabAccount {
    pub id: String,
    /// Display name and unique identifier.
    pub name: String,
    /// GitLab base URL without trailing slash, e.g. `https://gitlab.example.com`.
    pub url: String,
    /// Local directory that holds all cloned/adopted projects for this account.
    pub local_dir: String,
    /// Verify TLS certificates. Set to false only for self-signed GitLab.
    pub verify_tls: bool,
    pub created_at: i64,
}

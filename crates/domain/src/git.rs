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
    /// GitLab account this repository is managed under (None for manual repos).
    #[serde(default)]
    pub account_id: Option<String>,
    pub created_at: i64,
    pub last_fetch_at: Option<i64>,
    pub last_fetch_ok: Option<bool>,
    pub last_fetch_error: Option<String>,
}

/// User-defined environment profile used by the "switch all repos to an
/// environment" dialog. `domain` is the optional public domain used by the
/// deployment-chain strategy; `jenkins_env` maps this profile to Jenkins job
/// environment suffixes such as `hw-prod`, `test`, `dev`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitEnvProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub jenkins_env: String,
    pub created_at: i64,
}

/// Manual fallback mapping: repository -> branch for a specific environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoEnvBranch {
    pub repo_id: String,
    pub env_id: String,
    pub branch: String,
    pub updated_at: i64,
}

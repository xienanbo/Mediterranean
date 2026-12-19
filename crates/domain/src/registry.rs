use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const REGISTRY_PROVIDERS: [&str; 1] = ["nacos"];

fn default_group() -> String {
    "DEFAULT_GROUP".to_string()
}

/// A registry server configuration (Nacos today, other registries later).
/// Password (if any) lives in the vault under `registry:<id>:password`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegistrySource {
    pub id: String,
    pub name: String,
    pub provider: String,
    /// Normalized base URL without trailing slash or `/nacos` suffix.
    pub server_url: String,
    /// Empty means the public namespace.
    #[serde(default)]
    pub namespace: String,
    #[serde(default = "default_group")]
    pub group: String,
    pub username: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServiceInstance {
    pub registry_id: String,
    pub namespace: String,
    pub group: String,
    pub service: String,
    pub ip: String,
    pub port: u16,
    pub healthy: bool,
    pub enabled: bool,
    pub weight: Option<f64>,
    pub cluster: String,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    pub fetched_at: DateTime<Utc>,
}

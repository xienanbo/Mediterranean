use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How to authenticate to a host. Secrets themselves live in the vault,
/// only a reference key is stored here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthMethod {
    Password { secret_ref: String },
    PrivateKey { path: String, passphrase_ref: Option<String> },
    /// Placeholder for hosts auto-created by cloud sync; no SSH credential yet.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Host {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub auth: AuthMethod,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `Some("cloud")` for hosts auto-created from cloud instances. These hosts
    /// cannot be removed by the user; they follow the cloud sync lifecycle.
    #[serde(default)]
    pub managed_by: Option<String>,
    #[serde(default)]
    pub cloud_account_id: Option<String>,
    #[serde(default)]
    pub cloud_provider: Option<String>,
    #[serde(default)]
    pub cloud_instance_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Host {
    pub fn new(
        name: impl Into<String>,
        address: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        auth: AuthMethod,
        tags: Vec<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            address: address.into(),
            port,
            username: username.into(),
            auth,
            tags,
            managed_by: None,
            cloud_account_id: None,
            cloud_provider: None,
            cloud_instance_id: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn is_cloud_managed(&self) -> bool {
        self.managed_by.as_deref() == Some("cloud")
    }

    pub fn has_credentials(&self) -> bool {
        !matches!(self.auth, AuthMethod::None)
    }
}

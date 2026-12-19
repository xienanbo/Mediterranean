use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const NOTIFY_KINDS: [&str; 2] = ["webhook", "feishu"];

/// A notification target. Optional signing secret lives in the vault under
/// `notify:<id>:secret`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NotificationChannel {
    pub id: String,
    pub name: String,
    /// webhook | feishu
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub has_secret: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlertRule {
    pub id: String,
    pub name: String,
    /// Empty means "match every event type".
    #[serde(default)]
    pub event_types: Vec<String>,
    /// Empty means "all channels".
    #[serde(default)]
    pub channel_ids: Vec<String>,
    pub cooldown_seconds: u64,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlertDelivery {
    pub channel_id: String,
    pub channel_name: String,
    pub kind: String,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlertRecord {
    pub id: String,
    #[serde(default)]
    pub rule_id: Option<String>,
    #[serde(default)]
    pub rule_name: Option<String>,
    pub event_type: String,
    pub severity: String,
    pub title: String,
    pub message: String,
    pub dedup_key: String,
    #[serde(default)]
    pub deliveries: Vec<AlertDelivery>,
    pub created_at: DateTime<Utc>,
}

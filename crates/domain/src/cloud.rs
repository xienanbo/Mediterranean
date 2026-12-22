use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const PROVIDERS: [&str; 3] = ["aliyun", "huawei", "tencent"];

/// A cloud platform account. The secret access key is never stored here — it
/// lives in the encrypted vault under `cloud:<id>:secret`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudAccount {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub access_key_id: String,
    /// Explicit region list; empty means "provider default / auto-discover".
    #[serde(default)]
    pub regions: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Normalized cloud compute instance (ECS / CVM / Huawei ECS).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudInstance {
    pub provider: String,
    pub account_id: String,
    pub instance_id: String,
    pub name: String,
    pub region: String,
    pub zone: Option<String>,
    pub instance_type: Option<String>,
    pub status: String,
    pub public_ip: Option<String>,
    pub private_ip: Option<String>,
    pub os_name: Option<String>,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
    pub fetched_at: DateTime<Utc>,
}

/// Generic cloud resource discovered by a provider adapter (disk, EIP, VPC,
/// security group, HSS host, ELB/listener, certificate, RDS, DCS, RocketMQ,
/// SMN topic, OBS bucket, KMS key, SSH keypair, ...).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudResource {
    pub provider: String,
    pub account_id: String,
    pub resource_type: String,
    pub resource_id: String,
    pub name: String,
    pub region: String,
    pub status: Option<String>,
    /// Provider-specific detail JSON used for relationship matching and display.
    #[serde(default)]
    pub data: serde_json::Value,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudCostItem {
    pub product: String,
    pub amount: f64,
}

/// Cost summary returned by a provider adapter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudCostSummary {
    pub provider: String,
    pub period: String,
    pub currency: String,
    pub total: f64,
    pub by_product: Vec<CloudCostItem>,
    pub fetched_at: DateTime<Utc>,
}

/// Persisted cost record tied to an account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudCostRecord {
    pub account_id: String,
    pub provider: String,
    pub period: String,
    pub currency: String,
    pub total: f64,
    pub by_product: Vec<CloudCostItem>,
    pub fetched_at: DateTime<Utc>,
}

impl CloudCostRecord {
    pub fn from_summary(account_id: &str, summary: CloudCostSummary) -> Self {
        Self {
            account_id: account_id.to_string(),
            provider: summary.provider,
            period: summary.period,
            currency: summary.currency,
            total: summary.total,
            by_product: summary.by_product,
            fetched_at: summary.fetched_at,
        }
    }
}

/// Runtime monitor metrics for one cloud compute instance (read-only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudInstanceMetrics {
    pub provider: String,
    pub account_id: String,
    pub instance_id: String,
    #[serde(default)]
    pub cpu_percent: Option<f64>,
    #[serde(default)]
    pub memory_percent: Option<f64>,
    #[serde(default)]
    pub connections: Option<u64>,
    #[serde(default)]
    pub disk_read_bps: Option<f64>,
    #[serde(default)]
    pub disk_write_bps: Option<f64>,
    #[serde(default)]
    pub net_rx_bps: Option<f64>,
    #[serde(default)]
    pub net_tx_bps: Option<f64>,
    pub collected_at: DateTime<Utc>,
}

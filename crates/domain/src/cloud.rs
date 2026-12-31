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

/// Account balance snapshot from the provider billing API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CloudBalance {
    /// Spendable cash balance (元).
    pub cash: f64,
    /// Credit limit.
    pub credit: f64,
    /// Reward / coupon balance.
    pub voucher: f64,
    /// Deposit.
    pub deposit: f64,
    /// Outstanding debt amount.
    pub debt: f64,
    pub currency: String,
    #[serde(default)]
    pub breakdown: Vec<CloudBalanceItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudBalanceItem {
    pub account_type: String,
    pub label: String,
    pub amount: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudDailyCost {
    pub date: String,
    pub amount: f64,
}

/// One raw cost point from the cost-analysis API: date (day or month),
/// dimension value (product / resource id), amount.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudCostPoint {
    pub date: String,
    pub dimension: String,
    pub amount: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudCostSpike {
    /// surge = existing on-demand product spiked; new = on-demand product that
    /// had no cost in the previous 30 days.
    pub kind: String,
    pub product: String,
    pub date: String,
    pub amount: f64,
    pub baseline: f64,
    pub delta: f64,
    pub ratio: f64,
    /// high | medium
    pub severity: String,
    /// Daily cost of this product for the recent window (for sparkline).
    pub history: Vec<CloudDailyCost>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudRenewalItem {
    pub resource_id: String,
    pub name: String,
    pub service_type: String,
    pub resource_type: String,
    pub spec: Option<String>,
    pub region: Option<String>,
    /// RFC3339 UTC timestamp.
    pub expire_time: String,
    /// Days remaining (negative = already expired).
    pub days_left: i64,
    pub auto_renew: bool,
    pub expire_policy: Option<i64>,
    pub expire_policy_label: String,
    pub is_main: bool,
    /// Quoted renewal price for one month (元), when available.
    pub price: Option<f64>,
    pub quote_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudMonthlyCost {
    pub period: String,
    pub total: f64,
    pub by_product: Vec<CloudCostItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudResourceSpend {
    pub resource_id: String,
    pub name: String,
    pub resource_type: Option<String>,
    pub amount: f64,
    pub share: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudBudgetLine {
    pub label: String,
    pub amount: f64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudBudgetEstimate {
    pub lines: Vec<CloudBudgetLine>,
    pub total: f64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudBalanceAdvice {
    pub available: f64,
    pub daily_avg: f64,
    pub days_left: Option<f64>,
    pub next_30d_spend: f64,
    pub auto_renew_30d: f64,
    pub suggested_topup: f64,
    /// ok | warn | danger
    pub level: String,
    pub message: String,
}

/// Aggregated finance dashboard payload for one cloud account.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudFinanceOverview {
    /// Bumped when the payload semantics change so stale cache rows are ignored.
    pub schema_version: u32,
    pub account_id: String,
    pub account_name: String,
    pub provider: String,
    pub currency: String,
    pub fetched_at: DateTime<Utc>,
    pub balance: Option<CloudBalance>,
    pub balance_error: Option<String>,
    pub balance_advice: Option<CloudBalanceAdvice>,
    /// Pay-as-you-go alert rows for the latest finalized day
    /// (ordered by delta desc).
    pub spikes: Vec<CloudCostSpike>,
    /// Pay-as-you-go daily totals for the recent window.
    pub daily_total: Vec<CloudDailyCost>,
    /// Prepaid / one-off spend in the last 30 days (informational only).
    pub prepaid_30d_total: f64,
    /// Latest day with finalized cost data (usually yesterday).
    pub spike_last_date: Option<String>,
    /// Pay-as-you-go total of the latest finalized day.
    pub spike_last_total: Option<f64>,
    /// Average pay-as-you-go daily total of the 7 days before the latest day.
    pub spike_baseline: Option<f64>,
    pub spike_error: Option<String>,
    pub renewals: Vec<CloudRenewalItem>,
    pub renewals_30d_total: f64,
    pub renewals_30d_auto_total: f64,
    pub renewals_30d_manual_total: f64,
    pub renewals_error: Option<String>,
    pub renewal_quote_error: Option<String>,
    pub monthly: Vec<CloudMonthlyCost>,
    pub monthly_error: Option<String>,
    pub budget_next_month: Option<CloudBudgetEstimate>,
    pub budget_next_year: Option<CloudBudgetEstimate>,
    pub ranking_products: Vec<CloudCostItem>,
    pub ranking_resources: Vec<CloudResourceSpend>,
    pub ranking_error: Option<String>,
    pub errors: Vec<String>,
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

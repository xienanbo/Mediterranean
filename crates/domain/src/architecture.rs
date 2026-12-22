use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopologyNode {
    pub id: String,
    /// cloud_account | cloud_instance | host | registry | service | service_instance
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub sublabel: Option<String>,
    #[serde(default)]
    pub meta: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopologyEdge {
    pub source: String,
    pub target: String,
    /// belongs_to | hosted_on | registered_in | instance_of | runs_on
    pub kind: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopologyGraph {
    pub nodes: Vec<TopologyNode>,
    pub edges: Vec<TopologyEdge>,
    pub generated_at: DateTime<Utc>,
}

/// Runtime metrics for one architecture node (cloud monitor or SSH sample).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeMetricSample {
    pub node_id: String,
    /// huawei-ces | host-ssh | ...
    pub source: String,
    #[serde(default)]
    pub cpu_percent: Option<f64>,
    #[serde(default)]
    pub memory_percent: Option<f64>,
    #[serde(default)]
    pub memory_used_kb: Option<u64>,
    #[serde(default)]
    pub memory_total_kb: Option<u64>,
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

/// Aggregated live traffic on a link. `out_bps`/`in_bps` are relative to
/// `source` (bytes per second sent from source to target / received by source).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TopologyTraffic {
    pub source: String,
    pub target: String,
    /// service_call (instance↔instance) | tool_traffic (instance→middleware/tool)
    pub kind: String,
    pub connections: u64,
    pub out_bps: f64,
    pub in_bps: f64,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchitectureRuntime {
    pub metrics: Vec<NodeMetricSample>,
    pub traffic: Vec<TopologyTraffic>,
    pub collected_at: DateTime<Utc>,
    pub warnings: Vec<String>,
}

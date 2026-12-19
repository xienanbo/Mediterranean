use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyEffect {
    Deny,
    RequireConfirm,
}

/// A declarative command policy rule.
/// `hosts` is empty for "all hosts"; otherwise a rule matches when the host
/// name or one of its tags equals an entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolicyRule {
    pub id: String,
    pub description: String,
    pub pattern: String,
    pub effect: PolicyEffect,
    #[serde(default)]
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyCheckInput {
    pub command: String,
    pub host_name: Option<String>,
    #[serde(default)]
    pub host_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Deny {
        rule_id: String,
        reason: String,
    },
    RequireConfirm {
        rule_id: String,
        reason: String,
    },
}

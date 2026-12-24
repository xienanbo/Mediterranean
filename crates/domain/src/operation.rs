//! Operation policy models for non-SSH capabilities (git, jenkins).
//!
//! Shell commands on hosts are evaluated by the command policy engine
//! (`PolicyRule`). Local integrations have their own operation vocabulary
//! (`git switch`, `jenkins trigger`, ...) and therefore their own regex rule
//! family, while reusing the same `PolicyEffect` / `PolicyDecision` types and
//! the same human approval broker.

use serde::{Deserialize, Serialize};

use crate::policy::PolicyEffect;

/// A rule matched against the canonical text of an operation, scoped by
/// `operation` (e.g. `git`, `jenkins`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OperationRule {
    pub id: String,
    pub operation: String,
    pub description: String,
    pub pattern: String,
    pub effect: PolicyEffect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationCheckInput {
    /// Operation family: `git`, `jenkins`, ...
    pub operation: String,
    /// Canonical operation text, e.g. `git switch --repo gateway --rev abc --discard`.
    pub command: String,
    /// Target resource (repo name, job name, ...).
    pub target: Option<String>,
}

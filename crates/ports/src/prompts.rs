use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::PortError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmRequest {
    pub host_name: String,
    pub command: String,
    pub rule_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmOutcome {
    Approved,
    Denied,
    /// No interactive prompt is available (e.g. CLI invoked non-interactively by an AI agent).
    Unavailable,
}

/// Asks the operator to approve an action that policy marked as `RequireConfirm`.
#[async_trait]
pub trait Confirmer: Send + Sync {
    async fn confirm(&self, request: &ConfirmRequest) -> Result<ConfirmOutcome, PortError>;
}

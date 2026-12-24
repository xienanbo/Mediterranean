use async_trait::async_trait;
use domain::ApprovalRequest;

use crate::PortError;

/// Persistence for human approval requests shared by CLI (creates/consumes)
/// and desktop (lists pending / records decisions).
#[async_trait]
pub trait ApprovalStore: Send + Sync {
    async fn insert_approval(&self, request: &ApprovalRequest) -> Result<(), PortError>;
    async fn get_approval(&self, id: &str) -> Result<Option<ApprovalRequest>, PortError>;
    /// Pending requests (not expired) when `pending_only`, otherwise recent
    /// requests ordered newest first.
    async fn list_approvals(
        &self,
        pending_only: bool,
        limit: u32,
    ) -> Result<Vec<ApprovalRequest>, PortError>;
    /// Atomically mark a pending, unexpired request as approved/denied.
    /// Returns the updated request, or `None` when it was not pending/expired.
    async fn decide_approval(
        &self,
        id: &str,
        approve: bool,
        via: &str,
        now_ms: i64,
    ) -> Result<Option<ApprovalRequest>, PortError>;
    /// Atomically consume an approved, unexpired, unused request that matches
    /// the exact action (kind, target, command, rule_id).
    async fn consume_approval(
        &self,
        id: &str,
        kind: &str,
        target: &str,
        command: &str,
        rule_id: &str,
        now_ms: i64,
    ) -> Result<bool, PortError>;
}

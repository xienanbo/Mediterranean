use serde::{Deserialize, Serialize};

/// An action that policy marked as `require_confirm` and that must be
/// approved by a human through a human-only channel (desktop dialog or an
/// interactive terminal) before a non-interactive caller (CLI/AI) may run it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub id: String,
    /// What kind of action this approves. Currently `exec` (remote command).
    pub kind: String,
    /// Target of the action (resolved host name for `exec`).
    pub target: String,
    /// Exact command text the approval is bound to.
    pub command: String,
    /// Policy rule that triggered the confirmation requirement.
    pub rule_id: String,
    pub reason: String,
    /// `pending` | `approved` | `denied` | `consumed`
    pub status: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub decided_at: Option<i64>,
    /// `desktop` | `tty`
    pub decided_via: Option<String>,
    pub consumed_at: Option<i64>,
}

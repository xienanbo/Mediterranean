use serde::{Deserialize, Serialize};

/// One execution/audit record visible to the desktop "execution activity" view.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActivityRecord {
    pub id: i64,
    /// Unix milliseconds.
    pub ts: i64,
    /// Who triggered the action: `cli`, `desktop`, `internal`.
    pub actor: String,
    /// `exec` | `exec_failed` | `policy_denied` | `confirmation_required` |
    /// `confirmation_denied` | `approval_invalid`
    pub kind: String,
    /// Host name (or other target).
    pub target: String,
    pub command: Option<String>,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub summary: String,
}

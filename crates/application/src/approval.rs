//! Human approval broker and execution activity log.
//!
//! Non-interactive callers (CLI/AI) that hit a `require_confirm` rule get an
//! `approval_id` back. A human approves it through a human-only channel (the
//! desktop app, or `mediterranean approval approve` on an interactive
//! terminal), and the caller retries the exact same command with
//! `--approval <id>`.

use std::time::{SystemTime, UNIX_EPOCH};

use domain::{ActivityRecord, ApprovalRequest};
use ports::NewActivity;

use crate::{App, AppError};

/// How long a pending approval stays valid.
pub const APPROVAL_TTL_SECONDS: i64 = 1800;
const MAX_APPROVAL_PAGE: u32 = 200;
const MAX_ACTIVITY_PAGE: u32 = 500;
const MAX_COMMAND_CHARS: usize = 1000;
const MAX_SUMMARY_CHARS: usize = 300;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn clamp_limit(limit: Option<u32>, default: u32, max: u32) -> u32 {
    limit.unwrap_or(default).clamp(1, max)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

impl App {
    /// Create a pending approval request valid for [`APPROVAL_TTL_SECONDS`].
    pub async fn create_approval(
        &self,
        kind: &str,
        target: &str,
        command: &str,
        rule_id: &str,
        reason: &str,
    ) -> Result<ApprovalRequest, AppError> {
        let now = now_ms();
        // Reuse an identical, still-pending request instead of flooding the
        // human approval queue when callers retry the same command.
        if let Ok(pending) = self.approval_store.list_approvals(true, MAX_APPROVAL_PAGE).await {
            if let Some(existing) = pending.into_iter().find(|item| {
                item.kind == kind
                    && item.target == target
                    && item.command == command
                    && item.rule_id == rule_id
                    && item.expires_at > now
            }) {
                return Ok(existing);
            }
        }
        let request = ApprovalRequest {
            id: uuid::Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            target: target.to_string(),
            command: command.to_string(),
            rule_id: rule_id.to_string(),
            reason: reason.to_string(),
            status: "pending".to_string(),
            created_at: now,
            expires_at: now + APPROVAL_TTL_SECONDS * 1000,
            decided_at: None,
            decided_via: None,
            consumed_at: None,
        };
        self.approval_store.insert_approval(&request).await?;
        Ok(request)
    }

    pub async fn get_approval(&self, id: &str) -> Result<Option<ApprovalRequest>, AppError> {
        Ok(self.approval_store.get_approval(id).await?)
    }

    pub async fn pending_approvals(&self) -> Result<Vec<ApprovalRequest>, AppError> {
        Ok(self
            .approval_store
            .list_approvals(true, MAX_APPROVAL_PAGE)
            .await?)
    }

    pub async fn list_approvals(
        &self,
        pending_only: bool,
        limit: Option<u32>,
    ) -> Result<Vec<ApprovalRequest>, AppError> {
        let limit = clamp_limit(limit, 50, MAX_APPROVAL_PAGE);
        Ok(self
            .approval_store
            .list_approvals(pending_only, limit)
            .await?)
    }

    async fn decide_approval(
        &self,
        id: &str,
        approve: bool,
        via: &str,
    ) -> Result<ApprovalRequest, AppError> {
        let request = self
            .approval_store
            .get_approval(id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("approval '{id}'")))?;
        if request.status != "pending" {
            return Err(AppError::InvalidInput(format!(
                "approval '{id}' is already {}",
                request.status
            )));
        }
        let now = now_ms();
        if now >= request.expires_at {
            return Err(AppError::InvalidInput(format!(
                "approval '{id}' has expired"
            )));
        }
        let updated = self
            .approval_store
            .decide_approval(id, approve, via, now)
            .await?
            .ok_or_else(|| AppError::InvalidInput(format!("approval '{id}' is no longer pending")))?;
        if updated.status == "pending" {
            return Err(AppError::InvalidInput(format!(
                "approval '{id}' could not be updated (expired or already decided)"
            )));
        }
        Ok(updated)
    }

    /// Record a human approval. Callers must only expose this through a
    /// human-only channel (desktop dialog or interactive terminal).
    pub async fn approve_approval(&self, id: &str, via: &str) -> Result<ApprovalRequest, AppError> {
        self.decide_approval(id, true, via).await
    }

    pub async fn deny_approval(&self, id: &str, via: &str) -> Result<ApprovalRequest, AppError> {
        self.decide_approval(id, false, via).await
    }

    /// Consume an approval for an exact action. Returns `false` when the
    /// approval does not exist, is not approved, expired, already consumed, or
    /// bound to a different host/command/rule.
    pub(crate) async fn consume_approval(
        &self,
        id: &str,
        kind: &str,
        target: &str,
        command: &str,
        rule_id: &str,
    ) -> Result<bool, AppError> {
        Ok(self
            .approval_store
            .consume_approval(id, kind, target, command, rule_id, now_ms())
            .await?)
    }

    /// Best-effort activity/audit logging; failures never fail the action.
    pub(crate) async fn record_activity(
        &self,
        actor: &str,
        kind: &str,
        target: &str,
        command: Option<&str>,
        ok: bool,
        exit_code: Option<i32>,
        summary: &str,
    ) {
        let record = NewActivity {
            ts: now_ms(),
            actor: actor.to_string(),
            kind: kind.to_string(),
            target: target.to_string(),
            command: command.map(|c| truncate_chars(c, MAX_COMMAND_CHARS)),
            ok,
            exit_code,
            summary: truncate_chars(summary, MAX_SUMMARY_CHARS),
        };
        if let Err(err) = self.activity_store.append_activity(&record).await {
            tracing::warn!("failed to append activity log: {err}");
        }
    }

    pub async fn list_activity(&self, limit: Option<u32>) -> Result<Vec<ActivityRecord>, AppError> {
        let limit = clamp_limit(limit, 100, MAX_ACTIVITY_PAGE);
        Ok(self.activity_store.list_activity(limit).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_clamping_and_truncation() {
        assert_eq!(clamp_limit(None, 50, 200), 50);
        assert_eq!(clamp_limit(Some(0), 50, 200), 1);
        assert_eq!(clamp_limit(Some(9999), 50, 200), 200);
        assert_eq!(truncate_chars("abcd", 4), "abcd");
        assert_eq!(truncate_chars("abcde", 4), "abcd…");
    }
}

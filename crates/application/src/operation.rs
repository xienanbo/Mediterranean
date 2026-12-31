//! Operation policy gate shared by non-SSH capabilities (git, jenkins).
//!
//! Mirrors the host command policy gate in `exec.rs`: evaluate the operation
//! against its own regex rule family, then either allow, require an
//! interactive confirmation, or create a pending approval bound to the exact
//! operation text. Approved callers retry the exact same operation with
//! `--approval <id>`.
//!
//! Shell command rules and operation rules are separate lists on the same
//! `PolicyEngine`; new capabilities only need to emit a canonical operation
//! string and add rules for their own operation family.

use domain::{OperationCheckInput, PolicyDecision};
use ports::{ConfirmOutcome, ConfirmRequest};

use crate::{App, AppError};

#[derive(Debug, Clone)]
pub struct OperationOptions {
    /// Approval id supplied by CLI callers (`--approval`).
    pub approval_id: Option<String>,
    /// Activity actor: `cli`, `desktop`, ...
    pub actor: String,
    /// True only when the caller is an interactive human confirmation (the
    /// desktop UI has already asked the user). AI/CLI callers must never set
    /// this.
    pub human_approved: bool,
}

impl OperationOptions {
    pub fn cli(approval_id: Option<String>) -> Self {
        Self {
            approval_id,
            actor: "cli".to_string(),
            human_approved: false,
        }
    }

    pub fn desktop() -> Self {
        Self {
            approval_id: None,
            actor: "desktop".to_string(),
            human_approved: true,
        }
    }

    pub fn background() -> Self {
        Self {
            approval_id: None,
            actor: "desktop".to_string(),
            human_approved: false,
        }
    }
}

impl App {
    /// Evaluate an operation policy rule and run the shared approval flow.
    ///
    /// `command` is the canonical operation text (e.g.
    /// `git switch --repo gateway --rev <sha> --discard`). Approvals and the
    /// retry flag are bound to this exact text, target and rule id.
    pub(crate) async fn authorize_operation(
        &self,
        operation: &str,
        target: &str,
        command: &str,
        opts: &OperationOptions,
    ) -> Result<(), AppError> {
        let input = OperationCheckInput {
            operation: operation.to_string(),
            command: command.to_string(),
            target: Some(target.to_string()),
        };
        match self.policy.evaluate_operation(&input) {
            PolicyDecision::Allow => Ok(()),
            PolicyDecision::Deny { rule_id, reason } => {
                self.record_activity(
                    &opts.actor,
                    "policy_denied",
                    target,
                    Some(command),
                    false,
                    Some(4),
                    &format!("{rule_id}: {reason}"),
                )
                .await;
                Err(AppError::PolicyDenied { rule_id, reason })
            }
            PolicyDecision::RequireConfirm { rule_id, reason } => {
                if opts.human_approved {
                    return Ok(());
                }
                if let Some(id) = opts.approval_id.as_deref().filter(|id| !id.trim().is_empty()) {
                    let id = id.trim();
                    if self
                        .consume_approval(id, operation, target, command, &rule_id)
                        .await?
                    {
                        return Ok(());
                    }
                    let message =
                        format!("approval does not match this {operation} operation or expired/used");
                    self.record_activity(
                        &opts.actor,
                        "approval_invalid",
                        target,
                        Some(command),
                        false,
                        Some(3),
                        &message,
                    )
                    .await;
                    return Err(AppError::ApprovalInvalid(message));
                }
                let request = ConfirmRequest {
                    host_name: target.to_string(),
                    command: command.to_string(),
                    rule_id: rule_id.clone(),
                    reason: reason.clone(),
                };
                match self.confirmer.confirm(&request).await? {
                    ConfirmOutcome::Approved => Ok(()),
                    ConfirmOutcome::Denied => {
                        self.record_activity(
                            &opts.actor,
                            "confirmation_denied",
                            target,
                            Some(command),
                            false,
                            Some(3),
                            &format!("{rule_id}: {reason}"),
                        )
                        .await;
                        Err(AppError::ConfirmationDenied { rule_id, reason })
                    }
                    ConfirmOutcome::Unavailable => {
                        let approval = self
                            .create_approval(operation, target, command, &rule_id, &reason)
                            .await?;
                        self.record_activity(
                            &opts.actor,
                            "confirmation_required",
                            target,
                            Some(command),
                            false,
                            Some(3),
                            &format!("{rule_id}: {reason} (approval {})", approval.id),
                        )
                        .await;
                        Err(AppError::ConfirmationRequired {
                            rule_id,
                            reason,
                            target: target.to_string(),
                            command: command.to_string(),
                            approval_id: Some(approval.id),
                            hosts: Vec::new(),
                        })
                    }
                }
            }
        }
    }

    /// Operation rule set exposed to CLI/manifest inspection.
    pub fn policy_operation_rules(&self) -> Vec<domain::OperationRule> {
        self.policy.operation_rules()
    }
}

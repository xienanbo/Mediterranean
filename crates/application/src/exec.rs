use domain::{DomainEvent, PolicyCheckInput, PolicyDecision, PolicyRule};
use ports::{ConfirmOutcome, ConfirmRequest, ExecOutput};

use crate::{alert::AlertEvent, App, AppError};

impl App {
    /// Pure policy evaluation (no execution, no side effects).
    pub fn check_policy(&self, input: &PolicyCheckInput) -> PolicyDecision {
        self.policy.evaluate(input)
    }

    pub fn policy_rules(&self) -> Vec<PolicyRule> {
        self.policy.rules()
    }

    /// Programmatic command execution. Every CLI/AI invocation goes through here:
    /// policy evaluation, optional human confirmation, then transport execution.
    pub async fn exec_command(
        &self,
        host_ref: &str,
        command: &str,
    ) -> Result<ExecOutput, AppError> {
        self.exec_command_with_session(host_ref, None, command).await
    }

    /// Execute a command, optionally reusing the SSH connection of an already
    /// open interactive session (`session_id`). When no session is supplied a
    /// new SSH connection is opened (CLI/AI behavior).
    pub async fn exec_command_with_session(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        command: &str,
    ) -> Result<ExecOutput, AppError> {
        if command.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "command must not be empty".into(),
            ));
        }
        let host = self.resolve_host(host_ref).await?;
        let input = PolicyCheckInput {
            command: command.to_string(),
            host_name: Some(host.name.clone()),
            host_tags: host.tags.clone(),
        };
        match self.policy.evaluate(&input) {
            PolicyDecision::Allow => {}
            PolicyDecision::Deny { rule_id, reason } => {
                self.events.publish(DomainEvent::PolicyDenied {
                    host_name: Some(host.name.clone()),
                    command: command.to_string(),
                    rule_id: rule_id.clone(),
                });
                let _ = self
                    .trigger_alert(AlertEvent {
                        event_type: "policy_denied".to_string(),
                        severity: "warning".to_string(),
                        title: format!("策略拦截：{}", host.name),
                        message: format!(
                            "命令 `{command}` 被规则 {rule_id} 拒绝：{reason}"
                        ),
                        dedup_key: format!("policy_denied:{}:{rule_id}", host.id),
                    })
                    .await;
                return Err(AppError::PolicyDenied { rule_id, reason });
            }
            PolicyDecision::RequireConfirm { rule_id, reason } => {
                let request = ConfirmRequest {
                    host_name: host.name.clone(),
                    command: command.to_string(),
                    rule_id: rule_id.clone(),
                    reason: reason.clone(),
                };
                match self.confirmer.confirm(&request).await? {
                    ConfirmOutcome::Approved => {}
                    ConfirmOutcome::Denied => {
                        return Err(AppError::ConfirmationDenied { rule_id, reason });
                    }
                    ConfirmOutcome::Unavailable => {
                        return Err(AppError::ConfirmationRequired { rule_id, reason });
                    }
                }
            }
        }

        let output = match session_id.map(str::trim).filter(|sid| !sid.is_empty()) {
            Some(sid) => self.transport.exec_in_session(sid, command).await?,
            None => {
                let target = self.build_target(&host).await?;
                self.transport.exec(&target, command).await?
            }
        };
        self.events.publish(DomainEvent::CommandExecuted {
            host_id: host.id.clone(),
            command: command.to_string(),
            exit_code: output.exit_code,
        });
        Ok(output)
    }
}

impl App {
    /// Open an interactive SSH shell session (used by the desktop terminal).
    pub async fn open_shell(
        &self,
        host_ref: &str,
        cols: u32,
        rows: u32,
    ) -> Result<ports::ShellHandle, AppError> {
        let host = self.resolve_host(host_ref).await?;
        let target = self.build_target(&host).await?;
        let handle = self.transport.open_shell(&target, cols, rows).await?;
        self.events.publish(DomainEvent::SessionOpened {
            session_id: handle.session_id.clone(),
            host_id: host.id.clone(),
        });
        Ok(handle)
    }
}

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use domain::{DomainEvent, Host, PolicyCheckInput, PolicyDecision, PolicyRule};
use ports::{ConfirmOutcome, ConfirmRequest, ExecOutput};

use crate::{alert::AlertEvent, App, AppError};

/// Maximum number of hosts executed concurrently in a batch.
pub const DEFAULT_BATCH_PARALLEL: usize = 8;

/// Per-execution options inherited by nested commands (modules).
#[derive(Debug, Clone, Default)]
pub struct ExecOptions {
    /// One-time approval id previously approved by a human for this exact
    /// host + command + rule.
    pub approval_id: Option<String>,
    /// Per-command timeout. `None` or zero disables the limit.
    pub timeout: Option<Duration>,
    /// Who triggered the command (`cli`, `desktop`, `internal`).
    pub actor: Option<String>,
    /// Wrap the remote command with `bash -o pipefail -c ...` so a failing
    /// command anywhere in a pipeline determines the exit code.
    pub pipefail: bool,
}

#[derive(Debug)]
pub struct BatchExecOutcome {
    pub host: String,
    pub result: Result<ExecOutput, AppError>,
}

tokio::task_local! {
    static EXEC_CONTEXT: ExecOptions;
}

/// Run `future` with the given execution options active for nested
/// `exec_command*` calls (used by modules and shell entry points).
pub(crate) async fn with_exec_options<F: Future>(options: ExecOptions, future: F) -> F::Output {
    EXEC_CONTEXT.scope(options, future).await
}

fn current_options() -> ExecOptions {
    EXEC_CONTEXT
        .try_with(|options| options.clone())
        .unwrap_or_default()
}

fn summarize_output(output: &ExecOutput) -> String {
    let first_line = output
        .stdout
        .lines()
        .chain(output.stderr.lines())
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    format!("exit={} {}", output.exit_code, first_line.trim())
}

fn posix_single_quote(value: &str) -> Result<String, AppError> {
    if value.contains('\0') {
        return Err(AppError::InvalidInput(
            "command must not contain NUL bytes".into(),
        ));
    }
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
}

fn wrap_pipefail(command: &str) -> Result<String, AppError> {
    Ok(format!(
        "bash --noprofile --norc -o pipefail -c {}",
        posix_single_quote(command)?
    ))
}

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
        self.exec_inner(host_ref, None, command).await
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
        self.exec_inner(host_ref, session_id, command).await
    }

    /// Execute a command with explicit options (approval, timeout, actor).
    pub async fn exec_command_with_options(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        command: &str,
        options: ExecOptions,
    ) -> Result<ExecOutput, AppError> {
        with_exec_options(options, self.exec_inner(host_ref, session_id, command)).await
    }

    /// Execute one command across multiple already-resolved hosts.
    ///
    /// Policy is evaluated for every host before anything runs: any `deny`
    /// rejects the whole batch, and any `require_confirm` is handled once with
    /// a single approval bound to the exact resolved host list + command +
    /// rule set. Execution then runs with bounded concurrency and results are
    /// returned in the same order as `hosts`.
    pub async fn exec_commands_batch(
        self: &Arc<Self>,
        hosts: Vec<Host>,
        command: &str,
        options: ExecOptions,
    ) -> Result<Vec<BatchExecOutcome>, AppError> {
        if command.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "command must not be empty".into(),
            ));
        }
        if hosts.is_empty() {
            return Err(AppError::InvalidInput("no hosts selected".into()));
        }
        let actor = options.actor.clone().unwrap_or_else(|| "internal".to_string());

        // 1) Preflight policy on every host before executing anything.
        let mut denied: Option<(Host, String, String)> = None;
        let mut requires: Vec<(String, String, String)> = Vec::new();
        for host in &hosts {
            let input = PolicyCheckInput {
                command: command.to_string(),
                host_name: Some(host.name.clone()),
                host_tags: host.tags.clone(),
            };
            match self.policy.evaluate(&input) {
                PolicyDecision::Allow => {}
                PolicyDecision::Deny { rule_id, reason } => {
                    denied = Some((host.clone(), rule_id, reason));
                    break;
                }
                PolicyDecision::RequireConfirm { rule_id, reason } => {
                    requires.push((host.name.clone(), rule_id, reason));
                }
            }
        }
        if let Some((host, rule_id, reason)) = denied {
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
                    message: format!("命令 `{command}` 被规则 {rule_id} 拒绝：{reason}"),
                    dedup_key: format!("policy_denied:{}:{rule_id}", host.id),
                })
                .await;
            self.record_activity(
                &actor,
                "policy_denied",
                &host.name,
                Some(command),
                false,
                None,
                &format!("{rule_id}: {reason}"),
            )
            .await;
            return Err(AppError::PolicyDeniedOnHost {
                host: host.name,
                rule_id,
                reason,
            });
        }

        let target = hosts
            .iter()
            .map(|host| host.name.clone())
            .collect::<Vec<_>>()
            .join(",");

        if !requires.is_empty() {
            let mut rule_ids: Vec<String> = requires
                .iter()
                .map(|(_, rule_id, _)| rule_id.clone())
                .collect();
            rule_ids.sort();
            rule_ids.dedup();
            let rule_sig = rule_ids.join(",");
            let first_reason = &requires[0].2;
            let reason = if requires.iter().all(|(_, _, r)| r == first_reason) {
                first_reason.clone()
            } else {
                requires
                    .iter()
                    .map(|(host, _, r)| format!("{host}: {r}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            if let Some(approval_id) = options
                .approval_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let valid = self
                    .consume_approval(approval_id, "exec", &target, command, &rule_sig)
                    .await?;
                if !valid {
                    self.record_activity(
                        &actor,
                        "approval_invalid",
                        &target,
                        Some(command),
                        false,
                        None,
                        &format!("approval {approval_id} rejected for rule {rule_sig}"),
                    )
                    .await;
                    return Err(AppError::ApprovalInvalid(format!(
                        "approval '{approval_id}' is invalid, expired, already used, \
                         or does not match hosts '{target}' / this exact command / rule '{rule_sig}'"
                    )));
                }
            } else {
                let request = ConfirmRequest {
                    host_name: target.clone(),
                    command: command.to_string(),
                    rule_id: rule_sig.clone(),
                    reason: reason.clone(),
                };
                match self.confirmer.confirm(&request).await? {
                    ConfirmOutcome::Approved => {}
                    ConfirmOutcome::Denied => {
                        for (host_name, rule_id, host_reason) in &requires {
                            self.record_activity(
                                &actor,
                                "confirmation_denied",
                                host_name,
                                Some(command),
                                false,
                                None,
                                &format!("{rule_id}: {host_reason}"),
                            )
                            .await;
                        }
                        return Err(AppError::ConfirmationDenied {
                            rule_id: rule_sig,
                            reason,
                        });
                    }
                    ConfirmOutcome::Unavailable => {
                        let approval = self
                            .create_approval("exec", &target, command, &rule_sig, &reason)
                            .await?;
                        for (host_name, rule_id, host_reason) in &requires {
                            self.record_activity(
                                &actor,
                                "confirmation_required",
                                host_name,
                                Some(command),
                                false,
                                None,
                                &format!(
                                    "{rule_id}: {host_reason} (approval {})",
                                    approval.id
                                ),
                            )
                            .await;
                        }
                        return Err(AppError::ConfirmationRequired {
                            rule_id: rule_sig,
                            reason,
                            target,
                            command: command.to_string(),
                            approval_id: Some(approval.id),
                            hosts: hosts.iter().map(|host| host.name.clone()).collect(),
                        });
                    }
                }
            }
        }

        // 2) Execute with bounded concurrency, preserving input order.
        let max_parallel = DEFAULT_BATCH_PARALLEL.max(1);
        let mut slots: Vec<Option<BatchExecOutcome>> = (0..hosts.len()).map(|_| None).collect();
        let mut join_set = tokio::task::JoinSet::new();
        let mut next = 0usize;
        while next < hosts.len() || !join_set.is_empty() {
            while next < hosts.len() && join_set.len() < max_parallel {
                let app = Arc::clone(self);
                let host = hosts[next].clone();
                let host_name = host.name.clone();
                let task_command = command.to_string();
                let task_options = options.clone();
                let task_actor = actor.clone();
                let index = next;
                join_set.spawn(async move {
                    let result = app
                        .execute_transport(&host, None, &task_command, &task_options, &task_actor)
                        .await;
                    (
                        index,
                        BatchExecOutcome {
                            host: host_name,
                            result,
                        },
                    )
                });
                next += 1;
            }
            match join_set.join_next().await {
                Some(Ok((index, outcome))) => slots[index] = Some(outcome),
                Some(Err(err)) => {
                    return Err(AppError::Internal(format!("batch exec task failed: {err}")));
                }
                None => break,
            }
        }
        Ok(slots.into_iter().flatten().collect())
    }

    async fn exec_inner(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        command: &str,
    ) -> Result<ExecOutput, AppError> {
        let options = current_options();
        let actor = options.actor.as_deref().unwrap_or("internal");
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
                self.record_activity(
                    actor,
                    "policy_denied",
                    &host.name,
                    Some(command),
                    false,
                    None,
                    &format!("{rule_id}: {reason}"),
                )
                .await;
                return Err(AppError::PolicyDenied { rule_id, reason });
            }
            PolicyDecision::RequireConfirm { rule_id, reason } => {
                if let Some(approval_id) = options.approval_id.as_deref() {
                    let valid = self
                        .consume_approval(approval_id, "exec", &host.name, command, &rule_id)
                        .await?;
                    if !valid {
                        self.record_activity(
                            actor,
                            "approval_invalid",
                            &host.name,
                            Some(command),
                            false,
                            None,
                            &format!("approval {approval_id} rejected for rule {rule_id}"),
                        )
                        .await;
                        return Err(AppError::ApprovalInvalid(format!(
                            "approval '{approval_id}' is invalid, expired, already used, \
                             or does not match host '{}' / this exact command / rule '{rule_id}'",
                            host.name
                        )));
                    }
                } else {
                    let request = ConfirmRequest {
                        host_name: host.name.clone(),
                        command: command.to_string(),
                        rule_id: rule_id.clone(),
                        reason: reason.clone(),
                    };
                    match self.confirmer.confirm(&request).await? {
                        ConfirmOutcome::Approved => {}
                        ConfirmOutcome::Denied => {
                            self.record_activity(
                                actor,
                                "confirmation_denied",
                                &host.name,
                                Some(command),
                                false,
                                None,
                                &format!("{rule_id}: {reason}"),
                            )
                            .await;
                            return Err(AppError::ConfirmationDenied { rule_id, reason });
                        }
                        ConfirmOutcome::Unavailable => {
                            let approval = self
                                .create_approval("exec", &host.name, command, &rule_id, &reason)
                                .await?;
                            self.record_activity(
                                actor,
                                "confirmation_required",
                                &host.name,
                                Some(command),
                                false,
                                None,
                                &format!("{rule_id}: {reason} (approval {})", approval.id),
                            )
                            .await;
                            return Err(AppError::ConfirmationRequired {
                                rule_id,
                                reason,
                                target: host.name.clone(),
                                command: command.to_string(),
                                approval_id: Some(approval.id),
                                hosts: vec![host.name.clone()],
                            });
                        }
                    }
                }
            }
        }

        self.execute_transport(&host, session_id, command, &options, actor)
            .await
    }

    async fn execute_transport(
        &self,
        host: &Host,
        session_id: Option<&str>,
        command: &str,
        options: &ExecOptions,
        actor: &str,
    ) -> Result<ExecOutput, AppError> {
        let wire_command = if options.pipefail {
            wrap_pipefail(command)?
        } else {
            command.to_string()
        };
        let exec_future = async {
            match session_id.map(str::trim).filter(|sid| !sid.is_empty()) {
                Some(sid) => self
                    .transport
                    .exec_in_session(sid, &wire_command)
                    .await
                    .map_err(AppError::from),
                None => {
                    let target = self.build_target(host).await?;
                    self.transport
                        .exec(&target, &wire_command)
                        .await
                        .map_err(AppError::from)
                }
            }
        };
        let output = match options.timeout.filter(|d| !d.is_zero()) {
            Some(limit) => match tokio::time::timeout(limit, exec_future).await {
                Ok(Ok(output)) => output,
                Ok(Err(err)) => {
                    self.record_activity(
                        actor,
                        "exec_failed",
                        &host.name,
                        Some(command),
                        false,
                        None,
                        &err.to_string(),
                    )
                    .await;
                    return Err(err);
                }
                Err(_) => {
                    let message = format!("command timed out after {}s", limit.as_secs());
                    self.record_activity(
                        actor,
                        "exec_failed",
                        &host.name,
                        Some(command),
                        false,
                        None,
                        &message,
                    )
                    .await;
                    return Err(AppError::Timeout(message));
                }
            },
            None => match exec_future.await {
                Ok(output) => output,
                Err(err) => {
                    self.record_activity(
                        actor,
                        "exec_failed",
                        &host.name,
                        Some(command),
                        false,
                        None,
                        &err.to_string(),
                    )
                    .await;
                    return Err(err);
                }
            },
        };
        self.events.publish(DomainEvent::CommandExecuted {
            host_id: host.id.clone(),
            command: command.to_string(),
            exit_code: output.exit_code,
        });
        self.record_activity(
            actor,
            "exec",
            &host.name,
            Some(command),
            output.exit_code == 0,
            Some(output.exit_code),
            &summarize_output(&output),
        )
        .await;
        Ok(output)
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipefail_wrapper_quotes_the_original_command() {
        assert_eq!(
            wrap_pipefail("docker ps | head -n 1").unwrap(),
            "bash --noprofile --norc -o pipefail -c 'docker ps | head -n 1'"
        );
        let wrapped = wrap_pipefail("echo 'a b'").unwrap();
        assert!(wrapped.starts_with("bash --noprofile --norc -o pipefail -c '"));
        assert!(wrapped.contains("'\\''"));
        assert!(wrap_pipefail("echo \0").is_err());
    }
}

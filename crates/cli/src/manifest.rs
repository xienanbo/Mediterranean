use clap::{Arg, ArgAction, Command, CommandFactory};
use serde_json::{Value, json};

use crate::Cli;
use crate::agent::AGENT_DOC_VERSION;

pub fn build_manifest() -> Value {
    let cmd = Cli::command();
    let commands: Vec<Value> = cmd
        .get_subcommands()
        .map(|sub| {
            let mut path = vec![sub.get_name().to_string()];
            command_node(sub, &mut path)
        })
        .collect();
    let guides: Vec<Value> = crate::guide::topics()
        .iter()
        .map(|topic| json!({ "topic": topic.name, "summary": topic.summary }))
        .collect();

    json!({
        "schema_version": "1.0",
        "name": "mediterranean",
        "version": env!("CARGO_PKG_VERSION"),
        "agent_doc_version": AGENT_DOC_VERSION,
        "description": "Mediterranean: AI-callable cross-platform ops workbench (CLI entry)",
        "usage": "mediterranean [--json] [--data-dir DIR] <command> [options]",
        "conventions": {
            "json_flag": "--json",
            "data_dir_flag": "--data-dir",
            "approval_flag": "--approval",
            "dry_run": "`exec --dry-run` and `policy check` evaluate policy without executing or connecting.",
            "approval_flow": "Non-interactive calls that hit require_confirm create a pending approval (valid 300s) and fail with error code confirmation_required (exit 3) and error.details.approval_id. A human approves it in the desktop app or with `mediterranean approval approve <id>` on an interactive terminal; retry the exact same host/command/rule (or git/operation text) with `--approval <id>`.",
            "operation_policy": "Non-SSH operations (git, jenkins) have their own regex rule family (`mediterranean policy list` → operation_rules) sharing the same deny/require_confirm model and approval broker; `git switch` is high risk (confirm-git-switch / confirm-git-discard).",
            "discovery": "`mediterranean manifest`, `mediterranean guide [topic]`, `mediterranean --json context`, `mediterranean --json agent check`.",
            "error_envelope": "error = { code, message, hint?, retryable, details? }",
            "note": "Pass --json for machine-readable output. Human confirmation prompts are only available on an interactive terminal; non-interactive calls that need confirmation fail with error code confirmation_required (exit 3)."
        },
        "output_envelope": {
            "ok": "bool",
            "data": "any (null on error)",
            "error": {
                "code": "string",
                "message": "string",
                "hint": "string (optional, actionable next step)",
                "retryable": "bool",
                "details": "object (optional, e.g. approval id / host / command / rule for confirmation_required)"
            },
            "meta": { "version": "string", "elapsed_ms": "u64", "timestamp": "RFC3339 string" }
        },
        "exit_codes": {
            "0": "success",
            "1": "error (not_found / internal / host_key / ssh / timeout / vault / storage / cloud / notify / git / jenkins)",
            "2": "invalid_input",
            "3": "confirmation_required, confirmation_denied or approval_invalid",
            "4": "policy_denied"
        },
        "risk_levels": {
            "low": "read-only or metadata operation",
            "medium": "modifies local configuration or connects to a host",
            "high": "executes commands on hosts or handles secrets"
        },
        "guides": guides,
        "commands": commands,
        "modules": application::builtin_modules(),
    })
}

fn command_node(cmd: &Command, path: &mut Vec<String>) -> Value {
    let full_path = path.join(" ");
    let args: Vec<Value> = cmd
        .get_arguments()
        .filter(|arg| !matches!(arg.get_id().as_str(), "help" | "version"))
        .map(arg_node)
        .collect();

    let mut subcommands: Vec<Value> = Vec::new();
    for sub in cmd.get_subcommands() {
        path.push(sub.get_name().to_string());
        subcommands.push(command_node(sub, path));
        path.pop();
    }

    let mut node = json!({
        "path": full_path,
        "summary": cmd.get_about().map(|s| s.to_string()).unwrap_or_default(),
        "risk": risk_for(&full_path),
        "args": args,
        "subcommands": subcommands,
    });
    if full_path == "exec" || full_path == "module run" {
        node["requires_policy_gate"] = Value::Bool(true);
        node["requires_host_key_trust"] = Value::Bool(true);
    }
    if full_path == "git switch" {
        node["requires_policy_gate"] = Value::Bool(true);
        node["operation_policy"] = json!("git");
    }
    if full_path == "host test" {
        node["requires_host_key_trust"] = Value::Bool(true);
    }
    if full_path == "host edit" || full_path == "jenkins server add" {
        node["requires_vault"] = Value::Bool(true);
    }
    if matches!(
        full_path.as_str(),
        "cloud sync"
            | "cloud cost"
            | "cloud account test"
            | "registry sync"
            | "registry source test"
            | "architecture runtime"
            | "alert test"
    ) || full_path.starts_with("jenkins ")
    {
        node["calls_external_api"] = Value::Bool(true);
    }
    if let (Some(target), Value::Object(extra)) = (node.as_object_mut(), semantics(&full_path)) {
        for (key, value) in extra {
            target.insert(key, value);
        }
    }
    node
}

fn arg_node(arg: &Arg) -> Value {
    let takes_value = !matches!(
        arg.get_action(),
        ArgAction::SetTrue | ArgAction::SetFalse | ArgAction::Count | ArgAction::Help | ArgAction::Version
    );
    let name = arg.get_id().as_str();
    let possible_values: Vec<String> = arg
        .get_possible_values()
        .iter()
        .map(|value| value.get_name().to_string())
        .collect();
    json!({
        "name": name,
        "long": arg.get_long(),
        "short": arg.get_short().map(|c| c.to_string()),
        "help": arg.get_help().map(|s| s.to_string()).unwrap_or_default(),
        "required": arg.is_required_set(),
        "takes_value": takes_value,
        "value_name": arg.get_value_names().and_then(|names| names.first().map(|s| s.to_string())),
        "possible_values": possible_values,
        "global": arg.is_global_set(),
        "sensitive": is_sensitive_arg(name),
    })
}

fn is_sensitive_arg(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("password")
        || lower.contains("passphrase")
        || lower.contains("secret")
        || lower.contains("token")
}

fn semantics(path: &str) -> Value {
    let (side_effect, idempotent, confirmation_mode) = classify(path);
    let mut obj = json!({
        "side_effect": side_effect,
        "idempotent": idempotent,
        "confirmation_mode": confirmation_mode,
        "requires_human_confirmation": confirmation_mode == "human_only",
    });
    if let Some(examples) = examples_for(path) {
        obj["examples"] = examples;
    }
    if let Some(schema) = data_schema_for(path) {
        obj["data_schema"] = schema;
    }
    if let Some(note) = notes_for(path) {
        obj["notes"] = json!(note);
    }
    obj
}

fn classify(path: &str) -> (&'static str, bool, &'static str) {
    match path {
        "exec" | "module run" => ("executes_remote_command", false, "policy_gate"),
        "vault get" => ("reads_secret", true, "none"),
        "vault set" | "vault delete" => ("modifies_local_state", false, "none"),
        "vault list" => ("none", true, "none"),
        "host test" => ("connects_remote", true, "none"),
        "host add" | "host edit" | "host remove" | "host import" => {
            ("modifies_local_state", false, "none")
        }
        "known-hosts remove" => ("modifies_local_state", false, "none"),
        "cloud account add" | "cloud account edit" | "cloud account remove" => {
            ("modifies_local_state", false, "none")
        }
        "cloud account test" | "registry source test" => ("calls_external_api", true, "none"),
        "cloud sync" | "registry sync" => ("calls_external_api_and_updates_cache", false, "none"),
        "cloud cost" => ("reads_external_api_and_cache", true, "none"),
        "registry source add" | "registry source edit" | "registry source remove" => {
            ("modifies_local_state", false, "none")
        }
        "architecture runtime" => ("calls_external_api", true, "none"),
        "alert channel add" | "alert channel remove" | "alert rule add" | "alert rule remove" => {
            ("modifies_local_state", false, "none")
        }
        "alert test" => ("sends_external_notification", false, "none"),
        "agent install" => ("modifies_local_state", true, "none"),
        "agent setup" => ("modifies_local_state", false, "none"),
        "approval approve" | "approval deny" => ("modifies_local_state", false, "human_only"),
        _ => {
            if path.ends_with(" list")
                || matches!(
                    path,
                    "manifest"
                        | "guide"
                        | "context"
                        | "policy check"
                        | "policy list"
                        | "module list"
                        | "cloud instances"
                        | "registry services"
                        | "registry instances"
                        | "registry configs"
                        | "architecture graph"
                        | "alert history"
                        | "agent check"
                        | "agent print"
                        | "agent bootstrap"
                        | "activity list"
                )
            {
                ("none", true, "none")
            } else {
                match risk_for(path) {
                    "low" => ("none", true, "none"),
                    "medium" => ("modifies_local_state", false, "none"),
                    _ => ("executes_remote_command", false, "policy_gate"),
                }
            }
        }
    }
}

fn examples_for(path: &str) -> Option<Value> {
    let examples: &[&str] = match path {
        "manifest" => &["mediterranean manifest"],
        "guide" => &[
            "mediterranean guide",
            "mediterranean guide exec",
            "mediterranean --json guide approvals",
        ],
        "context" => &["mediterranean --json context"],
        "exec" => &[
            "mediterranean --json exec --host web-1 --cmd 'systemctl status nginx'",
            "mediterranean --json exec --host web-1 --cmd 'uptime' --dry-run",
            "mediterranean --json exec --host web-1 --cmd 'rm -f /tmp/a.log'",
            "mediterranean --json exec --host web-1 --cmd 'rm -f /tmp/a.log' --approval <approval-id>",
        ],
        "policy check" => &[
            "mediterranean --json policy check --cmd 'rm -rf /'",
            "mediterranean --json policy check --cmd 'systemctl restart nginx' --host web-1",
        ],
        "policy list" => &["mediterranean --json policy list"],
        "host list" => &["mediterranean --json host list"],
        "host add" => &[
            "printf '%s' \"$PASS\" | mediterranean --json host add --name web-1 --address 10.0.0.1 --port 22 --username root --password-stdin --tags prod,web",
            "mediterranean --json host add --name web-1 --address 10.0.0.1 --username root --identity-file ~/.ssh/id_ed25519",
        ],
        "host edit" => &[
            "mediterranean --json host edit web-1 --tags prod,web",
            "printf '%s' \"$NEW_PASS\" | mediterranean --json host edit web-1 --password-stdin",
        ],
        "host test" => &[
            "mediterranean --json host test web-1",
            "mediterranean --json host test --address 10.0.0.1 --port 22 --username root --password-stdin",
        ],
        "host remove" => &["mediterranean --json host remove web-1"],
        "host import" => &["mediterranean --json host import"],
        "known-hosts list" => &["mediterranean --json known-hosts list"],
        "known-hosts remove" => &["mediterranean --json known-hosts remove 10.0.0.1 --port 22"],
        "vault list" => &["mediterranean --json vault list"],
        "module list" => &["mediterranean --json module list"],
        "module run" => &[
            "mediterranean --json module run system-overview --host web-1",
            "mediterranean --json module run log-view --host web-1 --params '{\"path\":\"/var/log/app.log\",\"lines\":200}'",
            "mediterranean --json module run files --host web-1 --params '{\"action\":\"list\",\"path\":\"/\"}'",
        ],
        "cloud account add" => &[
            "printf '%s' \"$SECRET\" | mediterranean --json cloud account add --name ali-prod --provider aliyun --access-key-id AKID --secret-access-key-stdin --regions cn-hangzhou",
        ],
        "cloud account edit" => &[
            "mediterranean --json cloud account edit ali-prod --regions cn-hangzhou,cn-shanghai",
        ],
        "cloud account list" => &["mediterranean --json cloud account list"],
        "cloud account test" => &["mediterranean --json cloud account test ali-prod"],
        "cloud sync" => &["mediterranean --json cloud sync --account ali-prod"],
        "cloud instances" => &["mediterranean --json cloud instances --account ali-prod"],
        "cloud cost" => &["mediterranean --json cloud cost --account ali-prod --period 2026-11"],
        "registry source add" => &[
            "printf '%s' \"$NACOS_PASS\" | mediterranean --json registry source add --name nacos-prod --server-url http://127.0.0.1:8848 --username nacos --password-stdin",
        ],
        "registry source list" => &["mediterranean --json registry source list"],
        "registry source test" => &["mediterranean --json registry source test nacos-prod"],
        "registry sync" => &["mediterranean --json registry sync --source nacos-prod"],
        "registry services" => &["mediterranean --json registry services --source nacos-prod"],
        "registry instances" => &["mediterranean --json registry instances --source nacos-prod"],
        "registry configs" => &["mediterranean --json registry configs --source nacos-prod"],
        "architecture graph" => &["mediterranean --json architecture graph"],
        "architecture runtime" => &["mediterranean --json architecture runtime"],
        "alert channel add" => &[
            "printf '%s' \"$SIGN\" | mediterranean --json alert channel add --name ops-hook --kind webhook --url https://example.com/hook --secret-stdin",
        ],
        "alert channel list" => &["mediterranean --json alert channel list"],
        "alert rule add" => &[
            "mediterranean --json alert rule add --name policy-denied --event-types policy_denied --channels ops-hook --cooldown 300",
        ],
        "alert rule list" => &["mediterranean --json alert rule list"],
        "alert test" => &["mediterranean --json alert test --message 'smoke test'"],
        "alert history" => &["mediterranean --json alert history --limit 20"],
        "agent install" => &[
            "mediterranean --json agent install --scope user",
            "mediterranean --json agent install --install-dir D:\\Tools\\mediterranean --skip-path --skip-setup",
        ],
        "agent setup" => &[
            "mediterranean --json agent setup --target claude --scope user --dry-run",
            "mediterranean --json agent setup --target claude --scope user",
        ],
        "agent check" => &["mediterranean --json agent check"],
        "agent print" => &["mediterranean agent print --kind skill"],
        "agent bootstrap" => &["mediterranean agent bootstrap"],
        "approval list" => &["mediterranean --json approval list --pending"],
        "approval approve" => &["mediterranean approval approve <approval-id>"],
        "approval deny" => &["mediterranean approval deny <approval-id>"],
        "activity list" => &["mediterranean --json activity list --limit 20"],
        "jenkins server add" => &[
            "printf '%s' \"$JENKINS_TOKEN\" | mediterranean --json jenkins server add --url https://jenkins.example.com --username deploy --token-stdin",
        ],
        "jenkins server list" => &["mediterranean --json jenkins server list"],
        "jenkins server test" => &["mediterranean --json jenkins server test default"],
        "jenkins sync" => &["mediterranean --json jenkins sync"],
        "jenkins jobs" => &[
            "mediterranean --json jenkins jobs --env prod",
            "mediterranean --json jenkins jobs --service gateway",
        ],
        "jenkins builds" => &["mediterranean --json jenkins builds gateway-dev --limit 5"],
        "jenkins last-success" => &[
            "mediterranean --json jenkins last-success --job gateway-dev",
            "mediterranean --json jenkins last-success --service gateway --env dev",
        ],
        "git repo add" => &[
            "mediterranean --json git repo add --name gateway --path D:\\workspace\\gateway --service gateway",
        ],
        "git repo list" => &["mediterranean --json git repo list"],
        "git status" => &["mediterranean --json git status --repo gateway"],
        "git fetch" => &["mediterranean --json git fetch --repo gateway"],
        "git log" => &["mediterranean --json git log --repo gateway --limit 10"],
        "git switch" => &[
            "mediterranean --json git switch --repo gateway --env dev --dry-run",
            "mediterranean --json git switch --repo gateway --env dev",
            "mediterranean --json git switch --repo gateway --rev <full-sha> --approval <approval-id>",
        ],
        _ => return None,
    };
    Some(json!(examples))
}

fn data_schema_for(path: &str) -> Option<Value> {
    match path {
        "exec" => Some(json!({
            "host": "string",
            "stdout": "string (truncated when stdout_truncated is true)",
            "stdout_truncated": "bool",
            "stdout_total_bytes": "u64",
            "stderr": "string",
            "stderr_truncated": "bool",
            "stderr_total_bytes": "u64",
            "exit_code": "i32 (remote command exit code; 0 does not mean the CLI exit code)"
        })),
        "guide" => Some(json!({
            "topic": "string | null (list mode)",
            "content": "string (when a topic is given)",
            "version": "string",
            "agent_doc_version": "string"
        })),
        "approval list" => Some(json!({
            "approvals": "array of { id, kind, target, command, rule_id, reason, status, created_at, expires_at, decided_at, decided_via, consumed_at }"
        })),
        "activity list" => Some(json!({
            "activity": "array of { id, ts, actor, kind, target, command, ok, exit_code, summary } (newest first)"
        })),
        "agent check" => Some(json!({
            "cli_version": "string",
            "agent_doc_version": "string",
            "installed": "bool",
            "stale": "bool (true when injected docs are outdated or missing)",
            "cli_changed": "bool",
            "missing_files": "string[]",
            "state": "object | null",
            "command": "string (re-run to refresh injected files)",
            "on_path": "bool (whether `mediterranean` is resolvable from PATH)",
            "on_path_binary": "string | null"
        })),
        "agent install" => Some(json!({
            "cli_version": "string",
            "source": "string",
            "install_dir": "string",
            "installed_path": "string",
            "binary_action": "copied | up_to_date | kept_newer | already_installed",
            "installed_cli_version": "string | null",
            "path_updated": "bool",
            "path_present": "bool",
            "setup_action": "performed | up_to_date | skipped",
            "setup": "AgentSetupResult | null"
        })),
        "agent setup" => Some(json!({
            "target": "string (auto-detected from existing dirs when --target is omitted)",
            "scope": "string",
            "root": "string",
            "dry_run": "bool",
            "files": "array of { path, action(create|update|unchanged), bytes, note }",
            "state_path": "string"
        })),
        "host list" => Some(json!({ "hosts": "array of Host (id, name, address, port, username, tags, auth, managed_by, ...)" })),
        "module run" => Some(json!({
            "note": "module-specific JSON object; see `mediterranean --json module list`"
        })),
        "context" => Some(json!({
            "version": "string",
            "agent_doc_version": "string",
            "data_dir": "string",
            "hosts": "array of { id, name, address, port, username, tags, managed_by }",
            "jenkins_servers": "array of { id, name, url }",
            "git_repos": "array of { name, path, service, remote }",
            "counts": "{ hosts, cloud_accounts, registry_sources, alert_rules, policy_rules, operation_rules, pending_approvals, jenkins_servers, jenkins_jobs, git_repos }",
            "pending_approvals": "array of ApprovalRequest",
            "agent": "AgentCheckResult | null"
        })),
        "jenkins sync" => Some(json!({
            "servers": "array of { server_id, server_name, jobs, fetched_at }",
            "total_jobs": "usize"
        })),
        "jenkins jobs" => Some(json!({
            "jobs": "array of JenkinsJob { id, server_id, name, full_name, url, color, service, environment, last_build_number, last_build_result, last_success_number, last_success_time, last_success_duration_ms, last_failure_number, last_failure_time, last_duration_ms, synced_at }"
        })),
        "jenkins builds" => Some(json!({
            "job": "string",
            "builds": "array of { number, result, building, timestamp, duration_ms, url, parameters, commit_sha, branch, triggered_by, changes }"
        })),
        "jenkins last-success" => Some(json!({
            "server_id": "string",
            "server_name": "string",
            "job": "JenkinsJob",
            "build": "JenkinsBuildInfo",
            "commit_sha": "string (full git commit of the last successful build)"
        })),
        "git repo add" => Some(json!({
            "id": "string", "name": "string", "path": "string", "service": "string", "remote": "string", "created_at": "ms"
        })),
        "git repo list" => Some(json!({ "repos": "array of GitRepo" })),
        "git status" => Some(json!({
            "repo": "GitRepo",
            "status": "{ branch, head, subject, detached, dirty, untracked, changes } | null",
            "error": "string | null"
        })),
        "git fetch" => Some(json!({
            "reports": "array of { repo_id, repo_name, path, ok, fetched_at, fetch_output, note, head_before, head_after, fast_forwarded, error }"
        })),
        "git log" => Some(json!({
            "repo": "string",
            "commits": "array of { hash, short_hash, author, timestamp_ms, subject }"
        })),
        "git switch" => Some(json!({
            "repo_id": "string", "repo_name": "string", "path": "string",
            "previous_head": "string | null", "new_head": "string", "branch": "string | null",
            "subject": "string | null", "detached": "bool",
            "source": "rev | jenkins", "job_name": "string | null", "build_number": "u32 | null",
            "dry_run": "bool"
        })),
        _ => None,
    }
}

fn notes_for(path: &str) -> Option<&'static str> {
    match path {
        "exec" => Some(
            "Goes through policy gate + host-key trust. On require_confirm non-interactive calls return exit 3 confirmation_required with error.details.approval_id; retry the exact same host/command with --approval <id> after a human approves. Never rewrite commands to bypass a deny.",
        ),
        "module run" => Some(
            "Every remote command inside a module goes through the same policy gate; approval and timeout flags apply to each inner command.",
        ),
        "vault get" => Some("Prints plaintext secrets. AI/agent callers must not use this."),
        "host test" => Some(
            "On an unknown host key, an interactive terminal is required to trust the fingerprint; non-interactive callers get host_key_error and must ask the user. Prefer --password-stdin / --passphrase-stdin over literal secrets.",
        ),
        "host add" | "host edit" => Some(
            "Prefer --password-stdin / --passphrase-stdin over literal --password/--passphrase to keep secrets out of argv and shell history.",
        ),
        "approval approve" | "approval deny" => Some(
            "Human-only channel: requires an interactive terminal (non-TTY calls fail with human_channel_required). Use the desktop app when available.",
        ),
        "agent check" => Some(
            "When stale is true, ask the user before re-running the returned setup command. When on_path is false, ask the user to reopen the terminal or re-run agent/install.ps1 to fix PATH.",
        ),
        "agent bootstrap" | "agent setup" => Some(
            "One-shot install for users/AI: https://raw.githubusercontent.com/xienanbo/Mediterranean/main/agent/install.ps1 downloads the latest release, verifies SHA256, installs to %LOCALAPPDATA%\\Mediterranean\\bin, updates user PATH, then runs `agent setup` and `agent check`.",
        ),
        "agent install" => Some(
            "Self-provisioning entry used by the GUI installer and desktop startup: copies this executable to %LOCALAPPDATA%\\Mediterranean\\bin (keeps an already-installed newer standalone CLI), adds that directory to the user PATH, and refreshes agent setup when needed. Idempotent.",
        ),
        "jenkins server add" => Some(
            "Prefer --token-stdin over --token to keep the API token out of argv. Tokens live in the encrypted vault and are never returned by any command.",
        ),
        "jenkins builds" | "jenkins last-success" => Some(
            "Read-only. commit_sha is taken from the build's built revision, then commit-like parameters, then changeSet; a build without git metadata returns invalid_input rather than guessing.",
        ),
        "jenkins jobs" => Some(
            "Jobs are synced by `jenkins sync`. service/environment are parsed from `<service>-<env>` names (known envs: hw-prod, hw-test, prod, uat, test, dev).",
        ),
        "git switch" => Some(
            "High risk: goes through the operation policy gate (rules confirm-git-switch / confirm-git-discard). Non-interactive callers get exit 3 confirmation_required with error.details.approval_id; a human approves in the desktop app or `mediterranean approval approve <id>`, then retry the exact same command with --approval <id>. The approval is bound to repo name + resolved full commit SHA + --discard flag. Never bypass approval. Use --dry-run first to resolve the target.",
        ),
        "git fetch" => Some(
            "Only runs `git fetch --prune <remote>` and never moves HEAD. The desktop app also runs a background fetch/fast-forward every 5 minutes while open.",
        ),
        "git repo add" => Some(
            "Registers an existing local git repository; --service defaults to the repo name and is matched against Jenkins jobs `<service>-<env>`.",
        ),
        _ => None,
    }
}

fn risk_for(path: &str) -> &'static str {
    match path {
        "exec" | "module run" | "vault get" | "vault set" | "vault delete" | "git switch" => "high",
        "host add" | "host edit" | "host remove" | "host test" | "host import" | "known-hosts remove"
        | "cloud account add" | "cloud account edit" | "cloud account remove"
        | "cloud account test" | "cloud sync"
        | "registry source add" | "registry source edit" | "registry source remove"
        | "registry source test" | "registry sync"
        | "alert channel add" | "alert channel remove" | "alert rule add"
        | "alert rule remove" | "alert test"
        | "agent install" | "agent setup" | "approval approve" | "approval deny"
        | "jenkins server add" | "jenkins server remove" | "git repo add" | "git repo remove" => "medium",
        "host list" | "policy check" | "policy list" | "vault list" | "known-hosts list"
        | "module list" | "manifest" | "guide" | "context" | "host" | "policy" | "vault"
        | "known-hosts" | "module"
        | "cloud" | "cloud account" | "cloud account list" | "cloud instances" | "cloud cost"
        | "registry" | "registry source" | "registry source list" | "registry services"
        | "registry instances" | "registry configs" | "architecture" | "architecture graph"
        | "architecture runtime"
        | "alert" | "alert channel" | "alert channel list" | "alert rule" | "alert rule list"
        | "alert history"
        | "agent" | "agent check" | "agent print" | "agent bootstrap"
        | "approval" | "approval list" | "activity" | "activity list"
        | "jenkins" | "jenkins server" | "jenkins server list" | "jenkins server test"
        | "jenkins sync" | "jenkins jobs" | "jenkins builds" | "jenkins last-success"
        | "git" | "git repo" | "git repo list" | "git status" | "git fetch" | "git log" => "low",
        _ => "medium",
    }
}

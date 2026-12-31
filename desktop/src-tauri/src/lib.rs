mod cli_integration;
mod scheduler_tasks;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use application::{
    AlertTriggerResult, CloudAccountUpdate, CloudInstanceWithLink, CloudSyncResult, ExecOptions,
    GitEnvApplyResult, GitEnvPlan, GitFetchReport, GitLabProgressCallback, GitLabSyncProgress,
    GitLabSyncResult, GitRepoWithStatus, GitSwitchRequest, GitSwitchResult, HostUpdate, ImportSummary,
    JenkinsLastSuccess, JenkinsSyncResult, NewAlertRule, RepoCommitCount, NewChannel, NewCloudAccount,
    NewGitLabAccount, NewGitRepo, NewHost, NewJenkinsServer, NewRegistrySource, OperationOptions,
    RegistrySourceUpdate, RegistrySyncResult, ServiceInstanceWithLink, ServiceSummary,
    TestCloudAccountInput, TestGitLabAccountInput, TestHostInput, TestRegistrySourceInput,
    UpdateGitLabAccount, UpdateGitRepo, UpdateJenkinsServer,
};
use async_trait::async_trait;
use domain::{
    ActivityRecord, AlertRecord, AlertRule, ApprovalRequest, ArchitectureRuntime, CloudAccount,
    CloudCostRecord, CloudFinanceOverview, CloudResource, GitEnvProfile, GitLabAccount, GitRepo, Host, JenkinsJob,
    JenkinsServer, RepoEnvBranch,
    KnownHost, MessageCounts, MessageFilter, MessagePage, MessageRecord, ModuleInfo,
    NotificationChannel, PolicyRule, RegistryConfig, RegistrySource, TopologyGraph,
};
use ports::{
    ConfirmOutcome, ConfirmRequest, Confirmer, GitCommit, HostKeyApprover, JenkinsBuildInfo,
    PortError, ShellInput, ShellOutput,
};
use serde::Serialize;
use scheduler::{Scheduler, TaskStatusSnapshot, UiContext};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_notification::{Action, ActionPerformed, ActionType, NotificationExt};
use tokio::sync::{Mutex, mpsc, oneshot};

// ---------------------------------------------------------------------------
// Prompts: bridge application-level confirmation requests to the web UI
// ---------------------------------------------------------------------------

struct PendingPrompts {
    map: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl PendingPrompts {
    fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
}

#[derive(Clone, Serialize)]
struct PromptEvent {
    id: String,
    kind: String,
    title: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Clone)]
struct DesktopPrompts {
    app: AppHandle,
    pending: Arc<PendingPrompts>,
}

impl DesktopPrompts {
    async fn submit(&self, event: PromptEvent) -> Result<bool, PortError> {
        let id = event.id.clone();
        let (tx, rx) = oneshot::channel();
        self.pending.map.lock().await.insert(id.clone(), tx);
        if let Err(err) = self.app.emit("prompt://request", event) {
            self.pending.map.lock().await.remove(&id);
            return Err(PortError::Io(format!("emit prompt event: {err}")));
        }
        match tokio::time::timeout(Duration::from_secs(180), rx).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) => Ok(false),
            Err(_) => {
                self.pending.map.lock().await.remove(&id);
                Ok(false)
            }
        }
    }

    async fn ask(&self, kind: &str, title: &str, message: String) -> Result<bool, PortError> {
        let event = PromptEvent {
            id: uuid::Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            message,
            host: None,
            command: None,
            rule_id: None,
            reason: None,
        };
        self.submit(event).await
    }
}

#[async_trait]
impl Confirmer for DesktopPrompts {
    async fn confirm(&self, request: &ConfirmRequest) -> Result<ConfirmOutcome, PortError> {
        let message = format!(
            "主机：{}\n命令：{}\n规则：{} - {}",
            request.host_name, request.command, request.rule_id, request.reason
        );
        let event = PromptEvent {
            id: uuid::Uuid::new_v4().to_string(),
            kind: "confirm".to_string(),
            title: "确认执行高危命令".to_string(),
            message,
            host: Some(request.host_name.clone()),
            command: Some(request.command.clone()),
            rule_id: Some(request.rule_id.clone()),
            reason: Some(request.reason.clone()),
        };
        let approved = self.submit(event).await?;
        Ok(if approved {
            ConfirmOutcome::Approved
        } else {
            ConfirmOutcome::Denied
        })
    }
}

#[async_trait]
impl HostKeyApprover for DesktopPrompts {
    async fn approve_new_key(
        &self,
        host: &str,
        port: u16,
        fingerprint: &str,
    ) -> Result<bool, PortError> {
        let message = format!(
            "{}:{} 提供了一个未知的主机指纹：\n{}\n\n信任并保存该指纹吗？",
            host, port, fingerprint
        );
        self.ask("host_key", "未知主机密钥", message).await
    }
}

// ---------------------------------------------------------------------------
// State & IPC types
// ---------------------------------------------------------------------------

struct DesktopState {
    app: Arc<application::App>,
    prompts: Arc<PendingPrompts>,
    sessions: Arc<Mutex<HashMap<String, mpsc::Sender<ShellInput>>>>,
    scheduler: Scheduler,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ShellEvent {
    Data { data: String },
    Closed { reason: String },
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_hosts(state: State<'_, DesktopState>) -> Result<Vec<Host>, String> {
    state.app.list_hosts().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_host(
    state: State<'_, DesktopState>,
    name: String,
    address: String,
    port: u16,
    username: String,
    password: Option<String>,
    identity_file: Option<String>,
    passphrase: Option<String>,
    tags: Vec<String>,
) -> Result<Host, String> {
    state
        .app
        .add_host(NewHost {
            name,
            address,
            port,
            username,
            password,
            identity_file,
            passphrase,
            tags,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_host(
    state: State<'_, DesktopState>,
    host_ref: String,
    name: String,
    address: String,
    port: u16,
    username: String,
    password: Option<String>,
    identity_file: Option<String>,
    passphrase: Option<String>,
    tags: Vec<String>,
) -> Result<Host, String> {
    state
        .app
        .update_host(
            &host_ref,
            HostUpdate {
                name: Some(name),
                address: Some(address),
                port: Some(port),
                username: Some(username),
                password,
                identity_file,
                passphrase,
                tags: Some(tags),
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_host_draft(
    state: State<'_, DesktopState>,
    existing_id: Option<String>,
    address: String,
    port: u16,
    username: String,
    password: Option<String>,
    identity_file: Option<String>,
    passphrase: Option<String>,
) -> Result<String, String> {
    state
        .app
        .test_connection_draft(TestHostInput {
            existing_id,
            address,
            port,
            username,
            password,
            identity_file,
            passphrase,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_host(state: State<'_, DesktopState>, host_ref: String) -> Result<(), String> {
    state
        .app
        .remove_host(&host_ref)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_host(state: State<'_, DesktopState>, host_ref: String) -> Result<String, String> {
    state
        .app
        .test_connection(&host_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_cloud_accounts(state: State<'_, DesktopState>) -> Result<Vec<CloudAccount>, String> {
    state
        .app
        .list_cloud_accounts()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_cloud_account(
    state: State<'_, DesktopState>,
    name: String,
    provider: String,
    access_key_id: String,
    secret_access_key: String,
    regions: Vec<String>,
) -> Result<CloudAccount, String> {
    state
        .app
        .add_cloud_account(NewCloudAccount {
            name,
            provider,
            access_key_id,
            secret_access_key,
            regions,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_cloud_account(
    state: State<'_, DesktopState>,
    account_ref: String,
    name: Option<String>,
    provider: Option<String>,
    access_key_id: Option<String>,
    secret_access_key: Option<String>,
    regions: Option<Vec<String>>,
) -> Result<CloudAccount, String> {
    state
        .app
        .update_cloud_account(
            &account_ref,
            CloudAccountUpdate {
                name,
                provider,
                access_key_id,
                secret_access_key,
                regions,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_cloud_account(
    state: State<'_, DesktopState>,
    account_ref: String,
) -> Result<CloudAccount, String> {
    state
        .app
        .remove_cloud_account(&account_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_cloud_account(
    state: State<'_, DesktopState>,
    account_ref: String,
) -> Result<String, String> {
    state
        .app
        .test_cloud_account(&account_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_cloud_account_draft(
    state: State<'_, DesktopState>,
    existing_id: Option<String>,
    provider: String,
    access_key_id: String,
    secret_access_key: Option<String>,
    regions: Vec<String>,
) -> Result<String, String> {
    state
        .app
        .test_cloud_account_draft(TestCloudAccountInput {
            existing_id,
            provider,
            access_key_id,
            secret_access_key,
            regions,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_cloud(
    state: State<'_, DesktopState>,
    account_ref: Option<String>,
    period: Option<String>,
) -> Result<Vec<CloudSyncResult>, String> {
    state
        .app
        .sync_cloud(account_ref.as_deref(), period.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_cloud_instances(
    state: State<'_, DesktopState>,
    account_ref: Option<String>,
) -> Result<Vec<CloudInstanceWithLink>, String> {
    state
        .app
        .list_cloud_instances(account_ref.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_cloud_cost(
    state: State<'_, DesktopState>,
    account_ref: String,
    period: String,
    refresh: bool,
) -> Result<CloudCostRecord, String> {
    state
        .app
        .get_cloud_cost(&account_ref, &period, refresh)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_cloud_finance(
    state: State<'_, DesktopState>,
    account_ref: String,
    refresh: bool,
) -> Result<Option<CloudFinanceOverview>, String> {
    state
        .app
        .get_cloud_finance(&account_ref, refresh)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_registry_sources(
    state: State<'_, DesktopState>,
) -> Result<Vec<RegistrySource>, String> {
    state
        .app
        .list_registry_sources()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_registry_source(
    state: State<'_, DesktopState>,
    name: String,
    provider: String,
    server_url: String,
    username: Option<String>,
    password: Option<String>,
) -> Result<RegistrySource, String> {
    state
        .app
        .add_registry_source(NewRegistrySource {
            name,
            provider,
            server_url,
            username,
            password,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_registry_source(
    state: State<'_, DesktopState>,
    source_ref: String,
    name: Option<String>,
    provider: Option<String>,
    server_url: Option<String>,
    username: Option<String>,
    password: Option<String>,
) -> Result<RegistrySource, String> {
    state
        .app
        .update_registry_source(
            &source_ref,
            RegistrySourceUpdate {
                name,
                provider,
                server_url,
                username,
                password,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_registry_source(
    state: State<'_, DesktopState>,
    source_ref: String,
) -> Result<RegistrySource, String> {
    state
        .app
        .remove_registry_source(&source_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_registry_source(
    state: State<'_, DesktopState>,
    source_ref: String,
) -> Result<String, String> {
    state
        .app
        .test_registry_source(&source_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_registry_source_draft(
    state: State<'_, DesktopState>,
    existing_id: Option<String>,
    provider: String,
    server_url: String,
    username: Option<String>,
    password: Option<String>,
) -> Result<String, String> {
    state
        .app
        .test_registry_source_draft(TestRegistrySourceInput {
            existing_id,
            provider,
            server_url,
            username,
            password,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_registry(
    state: State<'_, DesktopState>,
    source_ref: Option<String>,
) -> Result<Vec<RegistrySyncResult>, String> {
    state
        .app
        .sync_registry(source_ref.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_registry_instances(
    state: State<'_, DesktopState>,
    source_ref: Option<String>,
) -> Result<Vec<ServiceInstanceWithLink>, String> {
    state
        .app
        .list_registry_instances(source_ref.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_registry_services(
    state: State<'_, DesktopState>,
    source_ref: Option<String>,
) -> Result<Vec<ServiceSummary>, String> {
    state
        .app
        .list_registry_services(source_ref.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_registry_configs(
    state: State<'_, DesktopState>,
    source_ref: Option<String>,
    namespace: Option<String>,
) -> Result<Vec<RegistryConfig>, String> {
    state
        .app
        .list_registry_configs(source_ref.as_deref(), namespace.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_architecture_graph(
    state: State<'_, DesktopState>,
) -> Result<TopologyGraph, String> {
    state
        .app
        .get_architecture_graph()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_architecture_runtime(
    state: State<'_, DesktopState>,
    refresh: Option<bool>,
) -> Result<ArchitectureRuntime, String> {
    if refresh != Some(true) {
        if let Some(cached) = state.app.cached_architecture_runtime() {
            return Ok(cached);
        }
    }
    state
        .app
        .clone()
        .get_architecture_runtime()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_ui_context(
    state: State<'_, DesktopState>,
    page: String,
    focused: bool,
    hidden: bool,
) -> Result<(), String> {
    state.scheduler.set_ui_context(UiContext {
        page,
        focused,
        hidden,
    });
    Ok(())
}

#[tauri::command]
async fn trigger_task(
    state: State<'_, DesktopState>,
    task_id: String,
    args: Option<serde_json::Value>,
    wait: Option<bool>,
) -> Result<serde_json::Value, String> {
    state
        .scheduler
        .trigger(&task_id, args, wait.unwrap_or(true))
        .await
}

#[tauri::command]
async fn scheduler_status(
    state: State<'_, DesktopState>,
) -> Result<Vec<TaskStatusSnapshot>, String> {
    Ok(state.scheduler.status())
}

#[tauri::command]
async fn list_notification_channels(
    state: State<'_, DesktopState>,
) -> Result<Vec<NotificationChannel>, String> {
    state
        .app
        .list_notification_channels()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_notification_channel(
    state: State<'_, DesktopState>,
    name: String,
    kind: String,
    url: String,
    secret: Option<String>,
) -> Result<NotificationChannel, String> {
    state
        .app
        .add_notification_channel(NewChannel {
            name,
            kind,
            url,
            secret,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_notification_channel(
    state: State<'_, DesktopState>,
    channel_ref: String,
) -> Result<NotificationChannel, String> {
    state
        .app
        .remove_notification_channel(&channel_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_alert_rules(state: State<'_, DesktopState>) -> Result<Vec<AlertRule>, String> {
    state.app.list_alert_rules().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_alert_rule(
    state: State<'_, DesktopState>,
    name: String,
    event_types: Vec<String>,
    channel_ids: Vec<String>,
    cooldown_seconds: Option<u64>,
    enabled: Option<bool>,
) -> Result<AlertRule, String> {
    state
        .app
        .add_alert_rule(NewAlertRule {
            name,
            event_types,
            channel_ids,
            cooldown_seconds,
            enabled,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_alert_rule(
    state: State<'_, DesktopState>,
    rule_ref: String,
) -> Result<AlertRule, String> {
    state
        .app
        .remove_alert_rule(&rule_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_test_alert(
    state: State<'_, DesktopState>,
    message: Option<String>,
) -> Result<AlertTriggerResult, String> {
    state
        .app
        .send_test_alert(message.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_notification_channel(
    state: State<'_, DesktopState>,
    channel_ref: String,
    message: Option<String>,
) -> Result<AlertRecord, String> {
    state
        .app
        .test_notification_channel(&channel_ref, message.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_alerts(
    state: State<'_, DesktopState>,
    limit: Option<u32>,
) -> Result<Vec<AlertRecord>, String> {
    state
        .app
        .list_alerts(limit)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_ssh_config(
    state: State<'_, DesktopState>,
    file: Option<String>,
) -> Result<ImportSummary, String> {
    state
        .app
        .import_ssh_config(file)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_known_hosts(state: State<'_, DesktopState>) -> Result<Vec<KnownHost>, String> {
    state.app.list_known_hosts().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_known_host(
    state: State<'_, DesktopState>,
    host: String,
    port: u16,
) -> Result<bool, String> {
    state
        .app
        .remove_known_host(&host, port)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn module_list(state: State<'_, DesktopState>) -> Vec<ModuleInfo> {
    state.app.list_modules()
}

#[tauri::command]
async fn run_module(
    state: State<'_, DesktopState>,
    host_ref: String,
    name: String,
    params: serde_json::Value,
    session_id: Option<String>,
) -> Result<serde_json::Value, String> {
    state
        .app
        .run_module_with_options(
            &host_ref,
            session_id.as_deref(),
            &name,
            params,
            ExecOptions {
                approval_id: None,
                timeout: None,
                actor: Some("desktop".to_string()),
                pipefail: false,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn exec_command(
    state: State<'_, DesktopState>,
    host_ref: String,
    command: String,
    session_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let output = state
        .app
        .exec_command_with_options(
            &host_ref,
            session_id.as_deref(),
            &command,
            ExecOptions {
                approval_id: None,
                timeout: None,
                actor: Some("desktop".to_string()),
                pipefail: false,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "stdout": output.stdout,
        "stderr": output.stderr,
        "exit_code": output.exit_code,
    }))
}

#[tauri::command]
async fn list_cloud_resources(
    state: State<'_, DesktopState>,
    account_ref: Option<String>,
) -> Result<Vec<CloudResource>, String> {
    state
        .app
        .list_cloud_resources(account_ref.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn policy_rules(state: State<'_, DesktopState>) -> Vec<PolicyRule> {
    state.app.policy_rules()
}

#[tauri::command]
async fn open_shell(
    state: State<'_, DesktopState>,
    host_id: String,
    cols: u32,
    rows: u32,
    on_event: Channel<ShellEvent>,
) -> Result<String, String> {
    let mut handle = state
        .app
        .open_shell(&host_id, cols, rows)
        .await
        .map_err(|e| e.to_string())?;
    let session_id = handle.session_id.clone();
    state
        .sessions
        .lock()
        .await
        .insert(session_id.clone(), handle.input.clone());
    let sessions = state.sessions.clone();
    let sid = session_id.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(msg) = handle.output.recv().await {
            match msg {
                ShellOutput::Data(bytes) => {
                    let data = String::from_utf8_lossy(&bytes).into_owned();
                    if on_event.send(ShellEvent::Data { data }).is_err() {
                        break;
                    }
                }
                ShellOutput::Closed { reason } => {
                    let _ = on_event.send(ShellEvent::Closed { reason });
                    break;
                }
            }
        }
        sessions.lock().await.remove(&sid);
    });
    Ok(session_id)
}

#[tauri::command]
async fn write_session(
    state: State<'_, DesktopState>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    let sender = state
        .sessions
        .lock()
        .await
        .get(&session_id)
        .cloned()
        .ok_or_else(|| "session not found".to_string())?;
    sender
        .send(ShellInput::Data(data.into_bytes()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resize_session(
    state: State<'_, DesktopState>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> Result<(), String> {
    let sender = state
        .sessions
        .lock()
        .await
        .get(&session_id)
        .cloned()
        .ok_or_else(|| "session not found".to_string())?;
    sender
        .send(ShellInput::Resize { cols, rows })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn close_session(state: State<'_, DesktopState>, session_id: String) -> Result<(), String> {
    if let Some(sender) = state.sessions.lock().await.remove(&session_id) {
        let _ = sender.send(ShellInput::Close).await;
    }
    Ok(())
}

#[tauri::command]
async fn respond_prompt(
    state: State<'_, DesktopState>,
    id: String,
    approved: bool,
) -> Result<(), String> {
    if let Some(tx) = state.prompts.map.lock().await.remove(&id) {
        let _ = tx.send(approved);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Message center persistence
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_messages(
    state: State<'_, DesktopState>,
    filter: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
) -> Result<MessagePage, String> {
    let filter = filter
        .as_deref()
        .map(MessageFilter::parse)
        .unwrap_or(MessageFilter::All);
    state
        .app
        .list_message_page(filter, page.unwrap_or(1), page_size.unwrap_or(0))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_message(state: State<'_, DesktopState>, message: MessageRecord) -> Result<(), String> {
    state
        .app
        .save_message(message)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_message_read(
    state: State<'_, DesktopState>,
    id: String,
    read: bool,
) -> Result<bool, String> {
    state
        .app
        .set_message_read(&id, read)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn mark_all_messages_read(state: State<'_, DesktopState>) -> Result<u64, String> {
    state
        .app
        .mark_all_messages_read()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn mark_messages_by_key_read(
    state: State<'_, DesktopState>,
    key: String,
) -> Result<u64, String> {
    state
        .app
        .mark_messages_by_key_read(&key)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_message(state: State<'_, DesktopState>, id: String) -> Result<bool, String> {
    state
        .app
        .delete_message(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_read_messages(state: State<'_, DesktopState>) -> Result<u64, String> {
    state
        .app
        .clear_read_messages()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn message_counts(state: State<'_, DesktopState>) -> Result<MessageCounts, String> {
    state
        .app
        .message_counts()
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Human approval queue (requests created by CLI/AI calls) & activity log
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_pending_approvals(
    state: State<'_, DesktopState>,
) -> Result<Vec<ApprovalRequest>, String> {
    state
        .app
        .pending_approvals()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_approval(
    state: State<'_, DesktopState>,
    id: String,
    approved: bool,
) -> Result<ApprovalRequest, String> {
    if approved {
        state
            .app
            .approve_approval(&id, "desktop")
            .await
            .map_err(|e| e.to_string())
    } else {
        state
            .app
            .deny_approval(&id, "desktop")
            .await
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn list_activity(
    state: State<'_, DesktopState>,
    limit: Option<u32>,
) -> Result<Vec<ActivityRecord>, String> {
    state
        .app
        .list_activity(limit)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_gitlab_accounts(
    state: State<'_, DesktopState>,
) -> Result<Vec<GitLabAccount>, String> {
    state
        .app
        .list_gitlab_accounts()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_gitlab_account(
    state: State<'_, DesktopState>,
    name: String,
    url: String,
    token: String,
    local_dir: String,
    verify_tls: bool,
) -> Result<GitLabAccount, String> {
    state
        .app
        .add_gitlab_account(NewGitLabAccount {
            name,
            url,
            token,
            local_dir,
            verify_tls,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_gitlab_account(
    state: State<'_, DesktopState>,
    account_ref: String,
    name: String,
    url: String,
    token: Option<String>,
    local_dir: String,
    verify_tls: bool,
) -> Result<GitLabAccount, String> {
    state
        .app
        .update_gitlab_account(
            &account_ref,
            UpdateGitLabAccount {
                name,
                url,
                token,
                local_dir,
                verify_tls,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_gitlab_account(
    state: State<'_, DesktopState>,
    account_ref: String,
) -> Result<GitLabAccount, String> {
    state
        .app
        .remove_gitlab_account(&account_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_gitlab_account(
    state: State<'_, DesktopState>,
    account_ref: String,
) -> Result<String, String> {
    state
        .app
        .test_gitlab_account(&account_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_gitlab_account_draft(
    state: State<'_, DesktopState>,
    existing_id: Option<String>,
    url: String,
    token: Option<String>,
    verify_tls: bool,
) -> Result<String, String> {
    state
        .app
        .test_gitlab_account_draft(TestGitLabAccountInput {
            existing_id,
            url,
            token,
            verify_tls,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_gitlab_account(
    state: State<'_, DesktopState>,
    account_ref: String,
    on_progress: Channel<GitLabSyncProgress>,
) -> Result<GitLabSyncResult, String> {
    let callback: GitLabProgressCallback = Arc::new(move |progress: GitLabSyncProgress| {
        let _ = on_progress.send(progress);
    });
    state
        .app
        .sync_gitlab_account(&account_ref, Some(callback))
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Jenkins & local Git repositories
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_jenkins_servers(
    state: State<'_, DesktopState>,
) -> Result<Vec<JenkinsServer>, String> {
    state
        .app
        .list_jenkins_servers()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_jenkins_server(
    state: State<'_, DesktopState>,
    name: String,
    url: String,
    username: String,
    token: String,
    verify_tls: bool,
) -> Result<JenkinsServer, String> {
    state
        .app
        .add_jenkins_server(NewJenkinsServer {
            name,
            url,
            username,
            token,
            verify_tls,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_jenkins_server(
    state: State<'_, DesktopState>,
    server_ref: String,
    name: String,
    url: String,
    username: String,
    token: Option<String>,
    verify_tls: bool,
) -> Result<JenkinsServer, String> {
    state
        .app
        .update_jenkins_server(
            &server_ref,
            UpdateJenkinsServer {
                name,
                url,
                username,
                token,
                verify_tls,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_jenkins_server(
    state: State<'_, DesktopState>,
    server: String,
) -> Result<JenkinsServer, String> {
    state
        .app
        .remove_jenkins_server(&server)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_jenkins_server(
    state: State<'_, DesktopState>,
    server: String,
) -> Result<String, String> {
    state
        .app
        .test_jenkins_server(&server)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_jenkins(
    state: State<'_, DesktopState>,
    server: Option<String>,
) -> Result<JenkinsSyncResult, String> {
    state
        .app
        .sync_jenkins(server.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_jenkins_jobs(
    state: State<'_, DesktopState>,
    env: Option<String>,
    service: Option<String>,
    search: Option<String>,
) -> Result<Vec<JenkinsJob>, String> {
    state
        .app
        .list_jenkins_jobs(env.as_deref(), service.as_deref(), search.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn jenkins_job_builds(
    state: State<'_, DesktopState>,
    job: String,
    limit: Option<u32>,
) -> Result<Vec<JenkinsBuildInfo>, String> {
    state
        .app
        .jenkins_builds(&job, limit)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn jenkins_last_success(
    state: State<'_, DesktopState>,
    job: Option<String>,
    service: Option<String>,
    env: Option<String>,
) -> Result<JenkinsLastSuccess, String> {
    let result = if let Some(job) = job {
        state.app.jenkins_last_success(&job).await
    } else {
        match (service, env) {
            (Some(service), Some(env)) => state.app.resolve_last_success(&service, &env).await,
            _ => Err(application::AppError::InvalidInput(
                "job or (service + env) is required".into(),
            )),
        }
    };
    result.map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_git_repos(state: State<'_, DesktopState>) -> Result<Vec<GitRepo>, String> {
    state
        .app
        .list_git_repos()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_git_repo_statuses(
    state: State<'_, DesktopState>,
) -> Result<Vec<GitRepoWithStatus>, String> {
    state
        .app
        .list_git_repos_with_status()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_git_repo_commit_counts(
    state: State<'_, DesktopState>,
) -> Result<Vec<RepoCommitCount>, String> {
    state
        .app
        .list_git_repo_commit_counts()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_git_repo(
    state: State<'_, DesktopState>,
    name: String,
    path: String,
    service: Option<String>,
    remote: Option<String>,
) -> Result<GitRepo, String> {
    state
        .app
        .add_git_repo(NewGitRepo {
            name,
            path,
            service,
            remote,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_git_repo(
    state: State<'_, DesktopState>,
    repo_ref: String,
    name: String,
    path: String,
    service: Option<String>,
    remote: Option<String>,
) -> Result<GitRepo, String> {
    state
        .app
        .update_git_repo(
            &repo_ref,
            UpdateGitRepo {
                name,
                path,
                service,
                remote,
            },
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_git_repo(
    state: State<'_, DesktopState>,
    name: String,
) -> Result<GitRepo, String> {
    state
        .app
        .remove_git_repo(&name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn fetch_git_repos(
    state: State<'_, DesktopState>,
    repo: Option<String>,
) -> Result<Vec<GitFetchReport>, String> {
    state
        .app
        .fetch_git_repos(repo.as_deref(), false, &OperationOptions::desktop())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn git_repo_log(
    state: State<'_, DesktopState>,
    repo: String,
    limit: Option<u32>,
) -> Result<Vec<GitCommit>, String> {
    state
        .app
        .git_repo_log(&repo, limit)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn switch_git_repo(
    state: State<'_, DesktopState>,
    repo: String,
    rev: Option<String>,
    env: Option<String>,
    discard: bool,
    dry_run: bool,
) -> Result<GitSwitchResult, String> {
    state
        .app
        .switch_git_repo(
            &repo,
            GitSwitchRequest {
                rev,
                env,
                discard,
                dry_run,
            },
            &OperationOptions::desktop(),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_git_envs(
    state: State<'_, DesktopState>,
) -> Result<Vec<GitEnvProfile>, String> {
    state.app.list_git_envs().await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_git_env(
    state: State<'_, DesktopState>,
    id: Option<String>,
    name: String,
    domain: String,
    jenkins_env: String,
) -> Result<GitEnvProfile, String> {
    state
        .app
        .save_git_env(id, name, domain, jenkins_env)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_git_env(state: State<'_, DesktopState>, reference: String) -> Result<(), String> {
    state
        .app
        .remove_git_env(&reference)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_repo_env_branches(
    state: State<'_, DesktopState>,
    env_ref: String,
) -> Result<Vec<RepoEnvBranch>, String> {
    state
        .app
        .list_repo_env_branches(&env_ref)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_repo_env_branch(
    state: State<'_, DesktopState>,
    repo_ref: String,
    env_ref: String,
    branch: Option<String>,
) -> Result<(), String> {
    state
        .app
        .set_repo_env_branch(&repo_ref, &env_ref, branch)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resolve_git_env_plan(
    state: State<'_, DesktopState>,
    env_ref: String,
    mode: String,
) -> Result<GitEnvPlan, String> {
    state
        .app
        .resolve_git_env_plan(&env_ref, &mode)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn apply_git_env_plan(
    state: State<'_, DesktopState>,
    env_ref: String,
    mode: String,
    strategy_id: String,
    discard: bool,
    dry_run: bool,
) -> Result<GitEnvApplyResult, String> {
    state
        .app
        .apply_git_env_plan(
            &env_ref,
            &mode,
            &strategy_id,
            discard,
            dry_run,
            &OperationOptions::desktop(),
        )
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn clamp_main_window_to_work_area(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Ok(Some(monitor)) = window.current_monitor() {
        let scale = if monitor.scale_factor() > 0.0 {
            monitor.scale_factor()
        } else {
            1.0
        };
        let area = monitor.work_area();
        let work_x = area.position.x as f64;
        let work_y = area.position.y as f64;
        let work_w = area.size.width as f64;
        let work_h = area.size.height as f64;
        let margin = 40.0 * scale;
        let max_w = (work_w - margin).max(320.0 * scale);
        let max_h = (work_h - margin).max(240.0 * scale);
        let target_w = (1280.0 * scale).min(max_w);
        let target_h = (820.0 * scale).min(max_h);
        let min_w = (1000.0 * scale).min(target_w);
        let min_h = (640.0 * scale).min(target_h);
        let _ = window.set_min_size(Some(PhysicalSize::new(
            min_w.round() as u32,
            min_h.round() as u32,
        )));
        let _ = window.set_size(PhysicalSize::new(
            target_w.round() as u32,
            target_h.round() as u32,
        ));
        let x = work_x + ((work_w - target_w) / 2.0).max(0.0);
        let y = work_y + ((work_h - target_h) / 2.0).max(0.0);
        let _ = window.set_position(PhysicalPosition::new(
            x.round() as i32,
            y.round() as i32,
        ));
    }
    let _ = window.show();
}

fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        // Brief always-on-top helps Windows bypass the foreground lock when
        // the user clicks the notification from another application.
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.set_always_on_top(false);
    }
}

fn truncate_for_notification(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app);
            let _ = app.emit("approval://refresh", ());
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // Installing/updating/running the desktop app always keeps the
            // bundled standalone CLI installed, on PATH and configured.
            if let Err(err) = cli_integration::ensure_cli_installed() {
                eprintln!("Mediterranean CLI integration skipped: {err}");
            }
            // Remember where this executable lives so the CLI can wake the
            // approval UI when it is not running yet.
            if let Ok(dir) = bootstrap::default_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::fs::write(
                        dir.join("desktop_exe_path.txt"),
                        exe.to_string_lossy().as_bytes(),
                    );
                }
            }
            let pending = Arc::new(PendingPrompts::new());
            let prompts = DesktopPrompts {
                app: app.handle().clone(),
                pending: pending.clone(),
            };
            let core = tauri::async_runtime::block_on(bootstrap::build_app(
                None,
                Arc::new(prompts.clone()),
                Arc::new(prompts),
            ))?;
            let scheduler = Scheduler::new();
            let mut scheduler_events = scheduler.subscribe();
            let scheduler_event_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match scheduler_events.recv().await {
                        Ok(event) => {
                            let _ = scheduler_event_handle.emit("scheduler://task-state", &event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
            scheduler_tasks::register_desktop_tasks(&scheduler, core.clone(), app.handle().clone());
            let scheduler_runner = scheduler.clone();
            tauri::async_runtime::spawn(async move {
                scheduler_runner.run().await;
            });
            app.manage(DesktopState {
                app: core.clone(),
                prompts: pending,
                sessions: Arc::new(Mutex::new(HashMap::new())),
                scheduler,
            });
            let _ = app.notification().register_action_types(vec![ActionType::builder(
                "mediterranean-approval",
            )
            .actions(vec![
                Action::builder("approve", "允许执行").build(),
                Action::builder("deny", "拒绝").build(),
            ])
            .build()]);

            let action_handle = app.handle().clone();
            let action_core = core.clone();
            let _ = app.notification().on_action(move |performed: &ActionPerformed| {
                let action_id = performed.action_id().to_string();
                let approval_id = performed
                    .notification()
                    .and_then(|notification| notification.extra().get("approval_id"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string);
                if action_id == "tap" {
                    focus_main_window(&action_handle);
                    if let Some(id) = approval_id {
                        let _ = action_handle
                            .emit("approval://focus", serde_json::json!({ "id": id }));
                    }
                    let _ = action_handle.emit("approval://refresh", ());
                    return;
                }
                let Some(id) = approval_id else {
                    return;
                };
                if action_id != "approve" && action_id != "deny" {
                    return;
                }
                let core = action_core.clone();
                let handle = action_handle.clone();
                let approve = action_id == "approve";
                tauri::async_runtime::spawn(async move {
                    let result = if approve {
                        core.approve_approval(&id, "desktop").await
                    } else {
                        core.deny_approval(&id, "desktop").await
                    };
                    if let Err(err) = result {
                        eprintln!("approval decision from notification failed: {err}");
                    }
                    let _ = handle.emit("approval://refresh", ());
                });
            });

            clamp_main_window_to_work_area(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_hosts,
            add_host,
            update_host,
            remove_host,
            test_host,
            test_host_draft,
            policy_rules,
            exec_command,
            import_ssh_config,
            list_known_hosts,
            remove_known_host,
            module_list,
            run_module,
            list_cloud_accounts,
            add_cloud_account,
            update_cloud_account,
            remove_cloud_account,
            test_cloud_account,
            test_cloud_account_draft,
            sync_cloud,
            list_cloud_instances,
            list_cloud_resources,
            get_cloud_cost,
            get_cloud_finance,
            list_registry_sources,
            add_registry_source,
            update_registry_source,
            remove_registry_source,
            test_registry_source,
            test_registry_source_draft,
            sync_registry,
            list_registry_instances,
            list_registry_services,
            list_registry_configs,
            get_architecture_graph,
            get_architecture_runtime,
            set_ui_context,
            trigger_task,
            scheduler_status,
            list_notification_channels,
            add_notification_channel,
            remove_notification_channel,
            list_alert_rules,
            add_alert_rule,
            remove_alert_rule,
            send_test_alert,
            test_notification_channel,
            list_alerts,
            open_shell,
            write_session,
            resize_session,
            close_session,
            respond_prompt,
            list_messages,
            save_message,
            set_message_read,
            mark_all_messages_read,
            mark_messages_by_key_read,
            delete_message,
            clear_read_messages,
            message_counts,
            list_pending_approvals,
            respond_approval,
            list_activity,
            list_gitlab_accounts,
            add_gitlab_account,
            update_gitlab_account,
            remove_gitlab_account,
            test_gitlab_account,
            test_gitlab_account_draft,
            sync_gitlab_account,
            list_jenkins_servers,
            add_jenkins_server,
            update_jenkins_server,
            remove_jenkins_server,
            test_jenkins_server,
            sync_jenkins,
            list_jenkins_jobs,
            jenkins_job_builds,
            jenkins_last_success,
            list_git_repos,
            list_git_repo_statuses,
            list_git_repo_commit_counts,
            add_git_repo,
            update_git_repo,
            remove_git_repo,
            fetch_git_repos,
            git_repo_log,
            switch_git_repo,
            list_git_envs,
            save_git_env,
            remove_git_env,
            list_repo_env_branches,
            set_repo_env_branch,
            resolve_git_env_plan,
            apply_git_env_plan
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mediterranean");
}

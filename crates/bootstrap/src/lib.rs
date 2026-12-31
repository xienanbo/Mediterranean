//! Composition root: wires concrete adapters into the application core.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use application::{App, EventBus, KnownHostsVerifier};
use ports::{
    ActivityStore, AlertStore, ApprovalStore, CloudProvider, CloudStore, Confirmer, GitLabApi,
    GitLabStore, GitOps, GitRepoStore, HostKeyApprover, HostRepository, JenkinsApi, JenkinsStore,
    KnownHostsStore, MessageStore, Notifier, RegistryProvider, RegistryStore,
};

#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    #[error("cannot resolve data directory: {0}")]
    DataDir(String),
    #[error("adapter init failed: {0}")]
    Adapter(String),
    #[error("io error: {0}")]
    Io(String),
}

/// Default data directory: OS application data dir (e.g. %APPDATA%\Mediterranean\data).
pub fn default_data_dir() -> Result<PathBuf, BootstrapError> {
    let dirs = directories::ProjectDirs::from("dev", "Mediterranean", "Mediterranean")
        .ok_or_else(|| BootstrapError::DataDir("home directory unavailable".into()))?;
    Ok(dirs.data_dir().to_path_buf())
}

pub fn init_data_dir(dir: &Path) -> Result<(), BootstrapError> {
    std::fs::create_dir_all(dir).map_err(|e| BootstrapError::Io(format!("create {}: {e}", dir.display())))
}

/// Build the application with all M0 adapters:
/// SQLite store, encrypted vault, TOML policy engine, russh transport, event bus.
pub async fn build_app(
    data_dir: Option<PathBuf>,
    confirmer: Arc<dyn Confirmer>,
    approver: Arc<dyn HostKeyApprover>,
) -> Result<Arc<App>, BootstrapError> {
    let data_dir = match data_dir {
        Some(dir) => dir,
        None => default_data_dir()?,
    };
    init_data_dir(&data_dir)?;

    let db_path = data_dir.join("mediterranean.db");
    let store = Arc::new(
        adapter_store::SqliteStore::connect(&db_path)
            .await
            .map_err(|e| BootstrapError::Adapter(e.to_string()))?,
    );
    let vault = Arc::new(
        adapter_vault::FileVault::open(&data_dir)
            .map_err(|e| BootstrapError::Adapter(e.to_string()))?,
    );
    let policy = Arc::new(
        adapter_policy::TomlPolicy::load_or_create(&data_dir.join("policy.toml"))
            .map_err(|e| BootstrapError::Adapter(e.to_string()))?,
    );

    let hosts: Arc<dyn HostRepository> = store.clone();
    let known_hosts: Arc<dyn KnownHostsStore> = store.clone();
    let verifier = Arc::new(KnownHostsVerifier::new(known_hosts.clone(), approver));
    let transport = Arc::new(adapter_ssh::SshClient::new(verifier));
    let events = Arc::new(EventBus::new(256));

    let cloud_store: Arc<dyn CloudStore> = store.clone();
    let cloud_providers: Vec<Arc<dyn CloudProvider>> = vec![
        Arc::new(adapter_cloud_aliyun::AliyunCloud::new()),
        Arc::new(adapter_cloud_huawei::HuaweiCloud::new()),
        Arc::new(adapter_cloud_tencent::TencentCloud::new()),
    ];
    let registry_store: Arc<dyn RegistryStore> = store.clone();
    let registry_providers: Vec<Arc<dyn RegistryProvider>> =
        vec![Arc::new(adapter_registry_nacos::NacosRegistry::new())];
    let alert_store: Arc<dyn AlertStore> = store.clone();
    let message_store: Arc<dyn MessageStore> = store.clone();
    let approval_store: Arc<dyn ApprovalStore> = store.clone();
    let activity_store: Arc<dyn ActivityStore> = store.clone();
    let jenkins_store: Arc<dyn JenkinsStore> = store.clone();
    let jenkins_api: Arc<dyn JenkinsApi> = Arc::new(adapter_jenkins::HttpJenkins::new());
    let git_store: Arc<dyn GitRepoStore> = store.clone();
    let gitlab_store: Arc<dyn GitLabStore> = store.clone();
    let gitlab_api: Arc<dyn GitLabApi> = Arc::new(adapter_gitlab::HttpGitLab::new());
    let git_ops: Arc<dyn GitOps> = Arc::new(adapter_git::SystemGit::new());
    let notifiers: Vec<Arc<dyn Notifier>> = vec![
        Arc::new(adapter_notify::WebhookNotifier::new()),
        Arc::new(adapter_notify::FeishuNotifier::new()),
    ];

    let app = App::new(
        hosts,
        known_hosts,
        vault,
        policy,
        transport,
        events,
        confirmer,
        cloud_store,
        cloud_providers,
        registry_store,
        registry_providers,
        alert_store,
        notifiers,
        message_store,
        approval_store,
        activity_store,
        jenkins_store,
        jenkins_api,
        git_store,
        gitlab_store,
        gitlab_api,
        git_ops,
    );
    // Ensure previously synced cloud ECS get their auto-managed workbench hosts.
    let _ = app.reconcile_cloud_hosts().await;
    Ok(Arc::new(app))
}

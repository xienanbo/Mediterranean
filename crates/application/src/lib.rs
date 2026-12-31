//! Application layer: use-case orchestration over ports.
//! This crate never depends on a concrete adapter.

mod alert;
mod approval;
mod architecture;
mod cloud;
mod cloud_finance;
mod error;
mod event_bus;
mod exec;
mod git;
mod git_env;
mod gitlab;
mod hosts;
mod import;
mod jenkins;
mod known_hosts;
mod message;
mod modules;
mod operation;
mod registry;
mod ssh_config;
mod vault;
mod verifier;

pub use alert::{AlertEvent, AlertTriggerResult, NewAlertRule, NewChannel};
pub use approval::APPROVAL_TTL_SECONDS;
pub use cloud::{
    CloudAccountUpdate, CloudInstanceWithLink, CloudSyncResult, NewCloudAccount,
    TestCloudAccountInput,
};
pub use registry::{
    NewRegistrySource, RegistrySourceUpdate, RegistrySyncResult, ServiceInstanceWithLink,
    ServiceSummary, TestRegistrySourceInput,
};
pub use error::AppError;
pub use event_bus::EventBus;
pub use exec::{BatchExecOutcome, DEFAULT_BATCH_PARALLEL, ExecOptions};
pub use git_env::{
    GitEnvApplyItem, GitEnvApplyResult, GitEnvPlan, GitEnvStep, GitEnvStrategyPlan, GitEnvTarget,
};
pub use git::{
    GitFetchReport, GitRepoWithStatus, GitSwitchRequest, GitSwitchResult, NewGitRepo,
    RepoCommitCount, UpdateGitRepo,
};
pub use gitlab::{
    GitLabProgressCallback, GitLabProjectFailure, GitLabSyncProgress, GitLabSyncResult,
    NewGitLabAccount, TestGitLabAccountInput, UpdateGitLabAccount,
};
pub use hosts::{HostUpdate, NewHost, TestHostInput};
pub use import::{ImportSkip, ImportSummary};
pub use jenkins::{
    JenkinsLastSuccess, JenkinsSyncResult, JenkinsSyncServerResult, NewJenkinsServer,
    UpdateJenkinsServer,
};
pub use modules::builtin_modules;
pub use operation::OperationOptions;
pub use verifier::KnownHostsVerifier;

use std::sync::Arc;

use ports::{
    ActivityStore, AlertStore, ApprovalStore, CloudProvider, CloudStore, Confirmer,
    CredentialVault, EventSink, GitLabApi, GitLabStore, GitOps, GitRepoStore, HostRepository,
    JenkinsApi, JenkinsStore, KnownHostsStore, MessageStore, Notifier, PolicyEngine,
    RegistryProvider, RegistryStore, Transport,
};

/// Composition root handle passed to shells (CLI / desktop / future adapters).
pub struct App {
    pub(crate) hosts: Arc<dyn HostRepository>,
    pub(crate) known_hosts: Arc<dyn KnownHostsStore>,
    pub(crate) vault: Arc<dyn CredentialVault>,
    pub(crate) policy: Arc<dyn PolicyEngine>,
    pub(crate) transport: Arc<dyn Transport>,
    pub(crate) events: Arc<dyn EventSink>,
    pub(crate) confirmer: Arc<dyn Confirmer>,
    pub(crate) cloud_store: Arc<dyn CloudStore>,
    pub(crate) cloud_providers: Vec<Arc<dyn CloudProvider>>,
    pub(crate) registry_store: Arc<dyn RegistryStore>,
    pub(crate) registry_providers: Vec<Arc<dyn RegistryProvider>>,
    pub(crate) alert_store: Arc<dyn AlertStore>,
    pub(crate) notifiers: Vec<Arc<dyn Notifier>>,
    pub(crate) message_store: Arc<dyn MessageStore>,
    pub(crate) approval_store: Arc<dyn ApprovalStore>,
    pub(crate) activity_store: Arc<dyn ActivityStore>,
    pub(crate) jenkins_store: Arc<dyn JenkinsStore>,
    pub(crate) jenkins_api: Arc<dyn JenkinsApi>,
    pub(crate) git_store: Arc<dyn GitRepoStore>,
    pub(crate) gitlab_store: Arc<dyn GitLabStore>,
    pub(crate) gitlab_api: Arc<dyn GitLabApi>,
    pub(crate) git_ops: Arc<dyn GitOps>,
    /// Latest architecture runtime snapshot (metrics + live traffic) refreshed
    /// by the background scheduler; read by the UI without re-sampling.
    pub(crate) architecture_runtime_cache: std::sync::RwLock<Option<domain::ArchitectureRuntime>>,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hosts: Arc<dyn HostRepository>,
        known_hosts: Arc<dyn KnownHostsStore>,
        vault: Arc<dyn CredentialVault>,
        policy: Arc<dyn PolicyEngine>,
        transport: Arc<dyn Transport>,
        events: Arc<dyn EventSink>,
        confirmer: Arc<dyn Confirmer>,
        cloud_store: Arc<dyn CloudStore>,
        cloud_providers: Vec<Arc<dyn CloudProvider>>,
        registry_store: Arc<dyn RegistryStore>,
        registry_providers: Vec<Arc<dyn RegistryProvider>>,
        alert_store: Arc<dyn AlertStore>,
        notifiers: Vec<Arc<dyn Notifier>>,
        message_store: Arc<dyn MessageStore>,
        approval_store: Arc<dyn ApprovalStore>,
        activity_store: Arc<dyn ActivityStore>,
        jenkins_store: Arc<dyn JenkinsStore>,
        jenkins_api: Arc<dyn JenkinsApi>,
        git_store: Arc<dyn GitRepoStore>,
        gitlab_store: Arc<dyn GitLabStore>,
        gitlab_api: Arc<dyn GitLabApi>,
        git_ops: Arc<dyn GitOps>,
    ) -> Self {
        Self {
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
            architecture_runtime_cache: std::sync::RwLock::new(None),
        }
    }
}

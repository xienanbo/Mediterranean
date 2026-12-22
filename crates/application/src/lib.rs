//! Application layer: use-case orchestration over ports.
//! This crate never depends on a concrete adapter.

mod alert;
mod architecture;
mod cloud;
mod error;
mod event_bus;
mod exec;
mod hosts;
mod import;
mod known_hosts;
mod message;
mod modules;
mod registry;
mod ssh_config;
mod vault;
mod verifier;

pub use alert::{AlertEvent, AlertTriggerResult, NewAlertRule, NewChannel};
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
pub use hosts::{HostUpdate, NewHost, TestHostInput};
pub use import::{ImportSkip, ImportSummary};
pub use modules::builtin_modules;
pub use verifier::KnownHostsVerifier;

use std::sync::Arc;

use ports::{
    AlertStore, CloudProvider, CloudStore, Confirmer, CredentialVault, EventSink, HostRepository,
    KnownHostsStore, MessageStore, Notifier, PolicyEngine, RegistryProvider, RegistryStore,
    Transport,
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
        }
    }
}

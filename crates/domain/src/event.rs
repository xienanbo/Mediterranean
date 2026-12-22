use serde::{Deserialize, Serialize};

/// Domain events published through the application event bus.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DomainEvent {
    HostAdded {
        host_id: String,
        name: String,
    },
    HostUpdated {
        host_id: String,
        name: String,
    },
    HostRemoved {
        host_id: String,
    },
    HostConnectionTested {
        host_id: String,
        ok: bool,
        message: String,
    },
    PolicyDenied {
        host_name: Option<String>,
        command: String,
        rule_id: String,
    },
    CommandExecuted {
        host_id: String,
        command: String,
        exit_code: i32,
    },
    SessionOpened {
        session_id: String,
        host_id: String,
    },
    SessionClosed {
        session_id: String,
        host_id: String,
    },
    AlertRaised {
        source: String,
        message: String,
    },
    CloudAccountAdded {
        account_id: String,
        name: String,
        provider: String,
    },
    CloudAccountUpdated {
        account_id: String,
        name: String,
        provider: String,
    },
    CloudAccountRemoved {
        account_id: String,
        name: String,
    },
    CloudSyncCompleted {
        account_id: String,
        instance_count: usize,
        linked_count: usize,
    },
    CloudCostFetched {
        account_id: String,
        period: String,
        total: f64,
    },
    RegistrySourceAdded {
        source_id: String,
        name: String,
        provider: String,
    },
    RegistrySourceUpdated {
        source_id: String,
        name: String,
        provider: String,
    },
    RegistrySourceRemoved {
        source_id: String,
        name: String,
    },
    RegistrySyncCompleted {
        source_id: String,
        service_count: usize,
        instance_count: usize,
    },
}

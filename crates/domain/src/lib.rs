//! Domain layer: pure data structures, no I/O.

pub mod activity;
pub mod alert;
pub mod approval;
pub mod architecture;
pub mod cloud;
pub mod event;
pub mod git;
pub mod gitlab;
pub mod host;
pub mod jenkins;
pub mod known_host;
pub mod message;
pub mod module;
pub mod operation;
pub mod policy;
pub mod registry;

pub use activity::ActivityRecord;
pub use alert::{AlertDelivery, AlertRecord, AlertRule, NotificationChannel, NOTIFY_KINDS};
pub use approval::ApprovalRequest;
pub use architecture::{TopologyEdge, TopologyGraph, TopologyNode};
pub use cloud::{
    CloudAccount, CloudBalance, CloudBalanceAdvice, CloudBalanceItem, CloudBudgetEstimate,
    CloudBudgetLine, CloudCostItem, CloudCostPoint, CloudCostRecord, CloudCostSpike,
    CloudCostSummary, CloudDailyCost, CloudFinanceOverview, CloudInstance, CloudMonthlyCost,
    CloudRenewalItem, CloudResource, CloudResourceSpend, PROVIDERS,
};
pub use event::DomainEvent;
pub use git::{GitEnvProfile, GitRepo, RepoEnvBranch};
pub use gitlab::GitLabAccount;
pub use host::{AuthMethod, Host};
pub use jenkins::{split_job_name, JenkinsJob, JenkinsServer};
pub use known_host::KnownHost;
pub use message::{MessageActionMeta, MessageCounts, MessageFilter, MessageLevel, MessagePage, MessageRecord};
pub use module::{ModuleInfo, ModuleParam};
pub use operation::{OperationCheckInput, OperationRule};
pub use policy::{PolicyCheckInput, PolicyDecision, PolicyEffect, PolicyRule};
pub use registry::{REGISTRY_PROVIDERS, RegistryConfig, RegistrySource, ServiceInstance};

pub use architecture::{ArchitectureRuntime, NodeMetricSample, TopologyTraffic};
pub use cloud::CloudInstanceMetrics;

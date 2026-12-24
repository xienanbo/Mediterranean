//! Ports layer: trait contracts between the application core and adapters.

pub mod alert;
pub mod approval;
pub mod audit;
pub mod cloud;
pub mod error;
pub mod events;
pub mod hosts;
pub mod message;
pub mod policy;
pub mod prompts;
pub mod registry;
pub mod transport;
pub mod vault;

pub use alert::{AlertStore, NotificationMessage, Notifier};
pub use approval::ApprovalStore;
pub use audit::{ActivityStore, NewActivity};
pub use cloud::{CloudCredentials, CloudProvider, CloudStore};
pub use error::PortError;
pub use events::EventSink;
pub use hosts::{HostRepository, KnownHostsStore};
pub use message::MessageStore;
pub use policy::PolicyEngine;
pub use prompts::{ConfirmOutcome, ConfirmRequest, Confirmer};
pub use registry::{RegistryProvider, RegistryStore};
pub use transport::{
    ExecOutput, HostKeyApprover, HostKeyVerifier, ShellHandle, ShellInput, ShellOutput, SshTarget,
    Transport,
};
pub use vault::CredentialVault;

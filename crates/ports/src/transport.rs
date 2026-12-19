use async_trait::async_trait;
use tokio::sync::{mpsc, oneshot};

use crate::PortError;

/// Resolved connection parameters, including secrets fetched from the vault.
#[derive(Debug, Clone)]
pub struct SshTarget {
    pub address: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub private_key_path: Option<String>,
    pub private_key_passphrase: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

pub enum ShellInput {
    Data(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Close,
    /// Run a one-shot exec request over the same SSH connection as this
    /// interactive session (without opening a new connection/session).
    Exec {
        command: String,
        reply: oneshot::Sender<Result<ExecOutput, PortError>>,
    },
}

pub enum ShellOutput {
    Data(Vec<u8>),
    Closed { reason: String },
}

pub struct ShellHandle {
    pub session_id: String,
    pub output: mpsc::Receiver<ShellOutput>,
    pub input: mpsc::Sender<ShellInput>,
}

/// Connection transport abstraction (SSH today, other protocols later).
#[async_trait]
pub trait Transport: Send + Sync {
    /// Connect and return the server host key fingerprint on success.
    async fn test(&self, target: &SshTarget) -> Result<String, PortError>;
    async fn exec(&self, target: &SshTarget, command: &str) -> Result<ExecOutput, PortError>;
    /// Execute a command over the existing connection of an open interactive
    /// session, so callers (e.g. desktop toolbox/quick exec) do not open a new
    /// SSH connection/session.
    async fn exec_in_session(
        &self,
        session_id: &str,
        command: &str,
    ) -> Result<ExecOutput, PortError>;
    async fn open_shell(
        &self,
        target: &SshTarget,
        cols: u32,
        rows: u32,
    ) -> Result<ShellHandle, PortError>;
}

/// Verifies the server host key against trusted fingerprints.
#[async_trait]
pub trait HostKeyVerifier: Send + Sync {
    async fn verify(&self, host: &str, port: u16, fingerprint: &str) -> Result<bool, PortError>;
}

/// Asks the user whether to trust a previously unseen host key.
#[async_trait]
pub trait HostKeyApprover: Send + Sync {
    async fn approve_new_key(
        &self,
        host: &str,
        port: u16,
        fingerprint: &str,
    ) -> Result<bool, PortError>;
}

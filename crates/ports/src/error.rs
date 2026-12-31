#[derive(Debug, thiserror::Error)]
pub enum PortError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("vault error: {0}")]
    Vault(String),
    #[error("ssh error: {0}")]
    Ssh(String),
    #[error("host key error: {0}")]
    HostKey(String),
    #[error("policy error: {0}")]
    Policy(String),
    #[error("cloud error: {0}")]
    Cloud(String),
    #[error("notify error: {0}")]
    Notify(String),
    #[error("git error: {0}")]
    Git(String),
    #[error("gitlab error: {0}")]
    GitLab(String),
    #[error("jenkins error: {0}")]
    Jenkins(String),
    #[error("io error: {0}")]
    Io(String),
}

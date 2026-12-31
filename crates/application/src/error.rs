use ports::PortError;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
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
    #[error("denied by policy ({rule_id}): {reason}")]
    PolicyDenied { rule_id: String, reason: String },
    #[error("denied by policy on {host} ({rule_id}): {reason}")]
    PolicyDeniedOnHost { host: String, rule_id: String, reason: String },
    #[error("confirmation required ({rule_id}): {reason}")]
    ConfirmationRequired {
        rule_id: String,
        reason: String,
        /// Target of the operation: host name for `exec`, comma-separated
        /// host names for a batch `exec`, repo name for git, ...
        target: String,
        command: String,
        approval_id: Option<String>,
        /// Resolved hosts covered by the approval (batch exec); empty for
        /// non-exec operations.
        hosts: Vec<String>,
    },
    #[error("confirmation denied ({rule_id}): {reason}")]
    ConfirmationDenied { rule_id: String, reason: String },
    #[error("approval is invalid: {0}")]
    ApprovalInvalid(String),
    #[error("command timed out: {0}")]
    Timeout(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<PortError> for AppError {
    fn from(err: PortError) -> Self {
        match err {
            PortError::NotFound(m) => AppError::NotFound(m),
            PortError::Storage(m) => AppError::Storage(m),
            PortError::Vault(m) => AppError::Vault(m),
            PortError::Ssh(m) => AppError::Ssh(m),
            PortError::HostKey(m) => AppError::HostKey(m),
            PortError::Policy(m) => AppError::Internal(format!("policy: {m}")),
            PortError::Cloud(m) => AppError::Cloud(m),
            PortError::Notify(m) => AppError::Notify(m),
            PortError::Git(m) => AppError::Git(m),
            PortError::GitLab(m) => AppError::GitLab(m),
            PortError::Jenkins(m) => AppError::Jenkins(m),
            PortError::Io(m) => AppError::Internal(m),
        }
    }
}

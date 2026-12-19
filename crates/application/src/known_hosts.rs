use domain::KnownHost;

use crate::{App, AppError};

impl App {
    /// List all trusted host key fingerprints.
    pub async fn list_known_hosts(&self) -> Result<Vec<KnownHost>, AppError> {
        Ok(self.known_hosts.list().await?)
    }

    /// Forget a trusted host key. The next connection will ask for approval again.
    pub async fn remove_known_host(&self, host: &str, port: u16) -> Result<bool, AppError> {
        if host.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "host must not be empty".into(),
            ));
        }
        if port == 0 {
            return Err(AppError::InvalidInput("port must be 1-65535".into()));
        }
        Ok(self.known_hosts.delete(host, port).await?)
    }
}

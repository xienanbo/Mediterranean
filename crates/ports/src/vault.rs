use async_trait::async_trait;

use crate::PortError;

/// Encrypted credential store. Keys are logical names (e.g. `host:<id>:password`).
#[async_trait]
pub trait CredentialVault: Send + Sync {
    async fn set(&self, key: &str, value: &str) -> Result<(), PortError>;
    async fn get(&self, key: &str) -> Result<Option<String>, PortError>;
    async fn delete(&self, key: &str) -> Result<bool, PortError>;
    async fn list_keys(&self) -> Result<Vec<String>, PortError>;
}

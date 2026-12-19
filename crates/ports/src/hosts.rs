use async_trait::async_trait;
use domain::{Host, KnownHost};

use crate::PortError;

#[async_trait]
pub trait HostRepository: Send + Sync {
    async fn list(&self) -> Result<Vec<Host>, PortError>;
    async fn get(&self, id: &str) -> Result<Option<Host>, PortError>;
    async fn find_by_name(&self, name: &str) -> Result<Option<Host>, PortError>;
    async fn save(&self, host: &Host) -> Result<(), PortError>;
    async fn delete(&self, id: &str) -> Result<bool, PortError>;
}

#[async_trait]
pub trait KnownHostsStore: Send + Sync {
    async fn get_fingerprint(&self, host: &str, port: u16) -> Result<Option<String>, PortError>;
    async fn save_fingerprint(
        &self,
        host: &str,
        port: u16,
        fingerprint: &str,
    ) -> Result<(), PortError>;
    async fn list(&self) -> Result<Vec<KnownHost>, PortError>;
    async fn delete(&self, host: &str, port: u16) -> Result<bool, PortError>;
}

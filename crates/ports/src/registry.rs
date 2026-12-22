use async_trait::async_trait;
use domain::{RegistryConfig, RegistrySource, ServiceInstance};

use crate::PortError;

/// Service registry adapter contract (Nacos today, Consul/Eureka/K8s later).
#[async_trait]
pub trait RegistryProvider: Send + Sync {
    fn provider(&self) -> &'static str;
    /// Fetch all service instances across every namespace and group reachable
    /// through this registry connection.
    async fn list_instances(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<Vec<ServiceInstance>, PortError>;
    /// Fetch configuration items across all namespaces (Nacos config center).
    async fn list_configs(
        &self,
        _source: &RegistrySource,
        _password: Option<&str>,
    ) -> Result<Vec<RegistryConfig>, PortError> {
        Ok(Vec::new())
    }
    /// Verify connectivity and credentials with a lightweight request.
    async fn test_connection(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<String, PortError> {
        let instances = self.list_instances(source, password).await?;
        Ok(format!("连接成功：发现 {} 个服务实例", instances.len()))
    }
}

#[async_trait]
pub trait RegistryStore: Send + Sync {
    async fn list_sources(&self) -> Result<Vec<RegistrySource>, PortError>;
    async fn get_source(&self, id: &str) -> Result<Option<RegistrySource>, PortError>;
    async fn find_source_by_name(&self, name: &str) -> Result<Option<RegistrySource>, PortError>;
    async fn save_source(&self, source: &RegistrySource) -> Result<(), PortError>;
    async fn delete_source(&self, id: &str) -> Result<bool, PortError>;
    async fn replace_instances(
        &self,
        registry_id: &str,
        instances: &[ServiceInstance],
    ) -> Result<(), PortError>;
    async fn list_instances(
        &self,
        registry_id: Option<&str>,
    ) -> Result<Vec<ServiceInstance>, PortError>;
    async fn replace_configs(
        &self,
        registry_id: &str,
        configs: &[RegistryConfig],
    ) -> Result<(), PortError>;
    async fn list_configs(
        &self,
        registry_id: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<Vec<RegistryConfig>, PortError>;
}

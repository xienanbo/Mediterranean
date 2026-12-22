use async_trait::async_trait;
use domain::{
    CloudAccount, CloudCostSummary, CloudInstance, CloudInstanceMetrics, CloudResource,
};

use crate::PortError;

#[derive(Debug, Clone)]
pub struct CloudCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// Cloud platform adapter contract. One implementation per provider.
#[async_trait]
pub trait CloudProvider: Send + Sync {
    /// One of: aliyun, huawei, tencent.
    fn provider(&self) -> &'static str;
    /// List compute instances. `regions` empty means provider default / auto-discover.
    async fn list_instances(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<Vec<CloudInstance>, PortError>;
    /// List auxiliary resources (disks, network, security, databases, ...)
    /// used by the architecture graph and asset pages. Providers that do not
    /// implement extended discovery return an empty list.
    async fn list_resources(
        &self,
        _creds: &CloudCredentials,
        _regions: &[String],
    ) -> Result<Vec<CloudResource>, PortError> {
        Ok(Vec::new())
    }
    /// Fetch current runtime metrics for compute instances (CPU, memory,
    /// connection count, disk I/O, network rates). Read-only monitoring API.
    async fn get_instance_metrics(
        &self,
        _creds: &CloudCredentials,
        _regions: &[String],
        _instances: &[CloudInstance],
    ) -> Result<Vec<CloudInstanceMetrics>, PortError> {
        Ok(Vec::new())
    }
    /// Verify connectivity and credentials with a lightweight request.
    /// Providers should override this with their cheapest authenticated call.
    async fn test_connection(
        &self,
        creds: &CloudCredentials,
        regions: &[String],
    ) -> Result<String, PortError> {
        let instances = self.list_instances(creds, regions).await?;
        Ok(format!("连接成功：发现 {} 台实例", instances.len()))
    }
    /// Query account spend for a billing period (`YYYY-MM`).
    async fn get_costs(
        &self,
        creds: &CloudCredentials,
        period: &str,
        region_hint: Option<&str>,
    ) -> Result<CloudCostSummary, PortError>;
}

#[async_trait]
pub trait CloudStore: Send + Sync {
    async fn list_accounts(&self) -> Result<Vec<CloudAccount>, PortError>;
    async fn get_account(&self, id: &str) -> Result<Option<CloudAccount>, PortError>;
    async fn find_account_by_name(&self, name: &str) -> Result<Option<CloudAccount>, PortError>;
    async fn save_account(&self, account: &CloudAccount) -> Result<(), PortError>;
    async fn delete_account(&self, id: &str) -> Result<bool, PortError>;
    async fn replace_instances(
        &self,
        account_id: &str,
        instances: &[CloudInstance],
    ) -> Result<(), PortError>;
    async fn list_instances(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<CloudInstance>, PortError>;
    async fn replace_resources(
        &self,
        account_id: &str,
        resources: &[CloudResource],
    ) -> Result<(), PortError>;
    async fn list_resources(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<CloudResource>, PortError>;
    async fn save_cost(
        &self,
        account_id: &str,
        cost: &domain::CloudCostRecord,
    ) -> Result<(), PortError>;
    async fn get_cost(
        &self,
        account_id: &str,
        period: &str,
    ) -> Result<Option<domain::CloudCostRecord>, PortError>;
}

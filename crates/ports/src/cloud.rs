use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{
    CloudAccount, CloudBalance, CloudCostPoint, CloudCostSummary, CloudFinanceOverview,
    CloudInstance, CloudInstanceMetrics, CloudRenewalItem, CloudResource,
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

    /// Query the account's current balance (cash / credit / voucher / debt).
    async fn get_account_balance(
        &self,
        _creds: &CloudCredentials,
    ) -> Result<CloudBalance, PortError> {
        Err(PortError::Cloud(format!(
            "provider '{}' does not support balance query",
            self.provider()
        )))
    }

    /// List prepaid (yearly/monthly) resources expiring in `[begin, end]`.
    async fn list_renewal_resources(
        &self,
        _creds: &CloudCredentials,
        _begin: DateTime<Utc>,
        _end: DateTime<Utc>,
    ) -> Result<Vec<CloudRenewalItem>, PortError> {
        Err(PortError::Cloud(format!(
            "provider '{}' does not support renewal query",
            self.provider()
        )))
    }

    /// Quote the renewal amount (one month) for up to N main resource ids.
    /// Returns resource_id -> amount.
    async fn get_renewal_prices(
        &self,
        _creds: &CloudCredentials,
        _resource_ids: &[String],
    ) -> Result<BTreeMap<String, f64>, PortError> {
        Err(PortError::Cloud(format!(
            "provider '{}' does not support renewal quoting",
            self.provider()
        )))
    }

    /// Query cost-analysis points grouped by one dimension.
    /// `time_measure_id`: 1 = day (date `YYYY-MM-DD`), 2 = month (`YYYY-MM`).
    /// `dimension_key`: e.g. `CLOUD_SERVICE_TYPE`, `RESOURCE_ID`.
    async fn get_cost_points(
        &self,
        _creds: &CloudCredentials,
        _begin: &str,
        _end: &str,
        _time_measure_id: u32,
        _dimension_key: &str,
    ) -> Result<Vec<CloudCostPoint>, PortError> {
        Err(PortError::Cloud(format!(
            "provider '{}' does not support cost analysis",
            self.provider()
        )))
    }

    /// Same as `get_cost_points`, but restricted to one dimension value list
    /// (e.g. `CHARGING_MODE` = `["3"]` for pay-as-you-go only).
    async fn get_cost_points_filtered(
        &self,
        _creds: &CloudCredentials,
        _begin: &str,
        _end: &str,
        _time_measure_id: u32,
        _dimension_key: &str,
        _filter_key: &str,
        _filter_values: &[String],
    ) -> Result<Vec<CloudCostPoint>, PortError> {
        Err(PortError::Cloud(format!(
            "provider '{}' does not support filtered cost analysis",
            self.provider()
        )))
    }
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
    async fn save_finance_overview(
        &self,
        account_id: &str,
        overview: &CloudFinanceOverview,
    ) -> Result<(), PortError>;
    async fn get_finance_overview(
        &self,
        account_id: &str,
    ) -> Result<Option<CloudFinanceOverview>, PortError>;
}

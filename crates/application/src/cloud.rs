use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::{
    CloudAccount, CloudCostRecord, CloudInstance, CloudResource, DomainEvent, Host, PROVIDERS,
};
use ports::{CloudCredentials, CloudProvider};
use serde::Serialize;
use uuid::Uuid;

use crate::{alert::AlertEvent, App, AppError};

#[derive(Debug, Clone)]
pub struct NewCloudAccount {
    pub name: String,
    pub provider: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub regions: Vec<String>,
}

/// A synced cloud instance plus the host it was automatically linked to.
#[derive(Debug, Clone, Serialize)]
pub struct CloudInstanceWithLink {
    #[serde(flatten)]
    pub instance: CloudInstance,
    pub linked_host_id: Option<String>,
    pub linked_host_name: Option<String>,
    pub link_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CloudSyncResult {
    pub account_id: String,
    pub account_name: String,
    pub provider: String,
    pub regions: Vec<String>,
    pub instance_count: usize,
    pub resource_count: usize,
    pub linked_count: usize,
    pub fetched_at: DateTime<Utc>,
    pub cost: Option<CloudCostRecord>,
    pub cost_error: Option<String>,
}

pub(crate) fn validate_cloud_period(period: &str) -> Result<(), AppError> {
    let bytes = period.as_bytes();
    let valid = bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
        && (1..=12).contains(&period[5..].parse::<u32>().unwrap_or(0));
    if !valid {
        return Err(AppError::InvalidInput(format!(
            "period must be YYYY-MM, got '{period}'"
        )));
    }
    Ok(())
}

/// Auto-link rule: public IP, then private IP, then host name == instance name / id.
pub(crate) fn link_instance_to_host<'a>(
    instance: &CloudInstance,
    hosts: &'a [Host],
) -> Option<(&'a Host, &'static str)> {
    if let Some(ip) = &instance.public_ip {
        if let Some(host) = hosts.iter().find(|h| h.address == *ip) {
            return Some((host, "public_ip"));
        }
    }
    if let Some(ip) = &instance.private_ip {
        if let Some(host) = hosts.iter().find(|h| h.address == *ip) {
            return Some((host, "private_ip"));
        }
    }
    if let Some(host) = hosts
        .iter()
        .find(|h| h.name == instance.name || h.name == instance.instance_id)
    {
        return Some((host, "name"));
    }
    None
}

impl App {
    fn cloud_provider(&self, provider: &str) -> Option<Arc<dyn CloudProvider>> {
        self.cloud_providers
            .iter()
            .find(|p| p.provider() == provider)
            .cloned()
    }

    pub async fn add_cloud_account(&self, input: NewCloudAccount) -> Result<CloudAccount, AppError> {
        let name = input.name.trim().to_string();
        let provider = input.provider.trim().to_lowercase();
        let access_key_id = input.access_key_id.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "cloud account name must not be empty".into(),
            ));
        }
        if !PROVIDERS.contains(&provider.as_str()) {
            return Err(AppError::InvalidInput(format!(
                "unsupported provider '{provider}' (expected one of: {})",
                PROVIDERS.join(", ")
            )));
        }
        if access_key_id.is_empty() {
            return Err(AppError::InvalidInput(
                "access_key_id must not be empty".into(),
            ));
        }
        if input.secret_access_key.trim().is_empty() {
            return Err(AppError::InvalidInput(
                "secret_access_key must not be empty".into(),
            ));
        }
        if self.cloud_store.find_account_by_name(&name).await?.is_some() {
            return Err(AppError::InvalidInput(format!(
                "cloud account name already exists: {name}"
            )));
        }
        let regions: Vec<String> = input
            .regions
            .into_iter()
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let account = CloudAccount {
            id: id.clone(),
            name,
            provider,
            access_key_id,
            regions,
            created_at: now,
            updated_at: now,
        };
        self.vault
            .set(&cloud_secret_ref(&id), &input.secret_access_key)
            .await?;
        self.cloud_store.save_account(&account).await?;
        self.events.publish(DomainEvent::CloudAccountAdded {
            account_id: id,
            name: account.name.clone(),
            provider: account.provider.clone(),
        });
        Ok(account)
    }

    pub async fn list_cloud_accounts(&self) -> Result<Vec<CloudAccount>, AppError> {
        Ok(self.cloud_store.list_accounts().await?)
    }

    pub async fn list_cloud_resources(
        &self,
        account_ref: Option<&str>,
    ) -> Result<Vec<CloudResource>, AppError> {
        let account_id = match account_ref {
            Some(reference) => Some(self.resolve_cloud_account(reference).await?.id),
            None => None,
        };
        Ok(self
            .cloud_store
            .list_resources(account_id.as_deref())
            .await?)
    }

    pub async fn resolve_cloud_account(&self, reference: &str) -> Result<CloudAccount, AppError> {
        if let Some(account) = self.cloud_store.get_account(reference).await? {
            return Ok(account);
        }
        if let Some(account) = self.cloud_store.find_account_by_name(reference).await? {
            return Ok(account);
        }
        Err(AppError::NotFound(format!(
            "cloud account '{reference}'"
        )))
    }

    pub async fn remove_cloud_account(&self, reference: &str) -> Result<CloudAccount, AppError> {
        let account = self.resolve_cloud_account(reference).await?;
        self.cloud_store.delete_account(&account.id).await?;
        let _ = self.vault.delete(&cloud_secret_ref(&account.id)).await;
        self.events.publish(DomainEvent::CloudAccountRemoved {
            account_id: account.id.clone(),
            name: account.name.clone(),
        });
        Ok(account)
    }

    async fn load_cloud_credentials(
        &self,
        account: &CloudAccount,
    ) -> Result<CloudCredentials, AppError> {
        let secret = self
            .vault
            .get(&cloud_secret_ref(&account.id))
            .await?
            .ok_or_else(|| {
                AppError::Vault(format!(
                    "missing secret access key for cloud account '{}'",
                    account.name
                ))
            })?;
        Ok(CloudCredentials {
            access_key_id: account.access_key_id.clone(),
            secret_access_key: secret,
        })
    }

    /// Sync one account (when `account_ref` is `Some`) or all accounts.
    /// When `period` is given, also fetch that period's cost for each account.
    pub async fn sync_cloud(
        &self,
        account_ref: Option<&str>,
        period: Option<&str>,
    ) -> Result<Vec<CloudSyncResult>, AppError> {
        if let Some(period) = period {
            validate_cloud_period(period)?;
        }
        let accounts = match account_ref {
            Some(reference) => vec![self.resolve_cloud_account(reference).await?],
            None => self.list_cloud_accounts().await?,
        };
        let mut results = Vec::new();
        for account in accounts {
            results.push(self.sync_cloud_account(&account, period).await?);
        }
        Ok(results)
    }

    async fn sync_cloud_account(
        &self,
        account: &CloudAccount,
        period: Option<&str>,
    ) -> Result<CloudSyncResult, AppError> {
        let provider = self.cloud_provider(&account.provider).ok_or_else(|| {
            AppError::InvalidInput(format!(
                "unsupported provider '{}' for account '{}'",
                account.provider, account.name
            ))
        })?;
        let creds = self.load_cloud_credentials(account).await?;
        let previous = self.cloud_store.list_instances(Some(&account.id)).await?;
        let mut instances = provider.list_instances(&creds, &account.regions).await?;
        for instance in &mut instances {
            instance.account_id = account.id.clone();
            instance.provider = account.provider.clone();
        }
        self.cloud_store
            .replace_instances(&account.id, &instances)
            .await?;
        let mut resources = match provider.list_resources(&creds, &account.regions).await {
            Ok(list) => list,
            Err(_) => Vec::new(),
        };
        for resource in &mut resources {
            resource.account_id = account.id.clone();
            resource.provider = account.provider.clone();
        }
        self.cloud_store
            .replace_resources(&account.id, &resources)
            .await?;
        let resource_count = resources.len();
        if !previous.is_empty() {
            let previous_ids: std::collections::BTreeSet<&str> = previous
                .iter()
                .map(|i| i.instance_id.as_str())
                .collect();
            let current_ids: std::collections::BTreeSet<&str> =
                instances.iter().map(|i| i.instance_id.as_str()).collect();
            let added: Vec<String> = instances
                .iter()
                .filter(|i| !previous_ids.contains(i.instance_id.as_str()))
                .map(|i| format!("{} ({})", i.name, i.instance_id))
                .collect();
            let removed: Vec<String> = previous
                .iter()
                .filter(|i| !current_ids.contains(i.instance_id.as_str()))
                .map(|i| format!("{} ({})", i.name, i.instance_id))
                .collect();
            if !added.is_empty() || !removed.is_empty() {
                let _ = self
                    .trigger_alert(AlertEvent {
                        event_type: "cloud_instances_changed".to_string(),
                        severity: "warning".to_string(),
                        title: format!("云实例变更：{}", account.name),
                        message: format!(
                            "新增 {} 台：{}；移除 {} 台：{}",
                            added.len(),
                            if added.is_empty() { "-".to_string() } else { added.join(", ") },
                            removed.len(),
                            if removed.is_empty() { "-".to_string() } else { removed.join(", ") }
                        ),
                        dedup_key: format!(
                            "cloud_instances_changed:{}:{}:{}",
                            account.id,
                            added.join(","),
                            removed.join(",")
                        ),
                    })
                    .await;
            }
        }
        let hosts = self.hosts.list().await?;
        let linked_count = instances
            .iter()
            .filter(|instance| link_instance_to_host(instance, &hosts).is_some())
            .count();
        let now = Utc::now();

        let mut cost = None;
        let mut cost_error = None;
        if let Some(period) = period {
            match provider
                .get_costs(&creds, period, account.regions.first().map(String::as_str))
                .await
            {
                Ok(summary) => {
                    let record = CloudCostRecord::from_summary(&account.id, summary);
                    self.cloud_store.save_cost(&account.id, &record).await?;
                    self.events.publish(DomainEvent::CloudCostFetched {
                        account_id: account.id.clone(),
                        period: record.period.clone(),
                        total: record.total,
                    });
                    cost = Some(record);
                }
                Err(err) => {
                    cost_error = Some(err.to_string());
                }
            }
        }
        self.events.publish(DomainEvent::CloudSyncCompleted {
            account_id: account.id.clone(),
            instance_count: instances.len(),
            linked_count,
        });
        Ok(CloudSyncResult {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            provider: account.provider.clone(),
            regions: account.regions.clone(),
            instance_count: instances.len(),
            resource_count,
            linked_count,
            fetched_at: now,
            cost,
            cost_error,
        })
    }

    /// List synced instances with dynamic host auto-linking against current hosts.
    pub async fn list_cloud_instances(
        &self,
        account_ref: Option<&str>,
    ) -> Result<Vec<CloudInstanceWithLink>, AppError> {
        let account_id = match account_ref {
            Some(reference) => Some(self.resolve_cloud_account(reference).await?.id),
            None => None,
        };
        let instances = self
            .cloud_store
            .list_instances(account_id.as_deref())
            .await?;
        let hosts = self.hosts.list().await?;
        Ok(instances
            .into_iter()
            .map(|instance| {
                let link = link_instance_to_host(&instance, &hosts);
                let linked_host_id = link.as_ref().map(|(host, _)| host.id.clone());
                let linked_host_name = link.as_ref().map(|(host, _)| host.name.clone());
                let link_reason = link.as_ref().map(|(_, reason)| (*reason).to_string());
                CloudInstanceWithLink {
                    instance,
                    linked_host_id,
                    linked_host_name,
                    link_reason,
                }
            })
            .collect())
    }

    /// Query cost for an account and period; uses cached record unless `refresh`.
    pub async fn get_cloud_cost(
        &self,
        account_ref: &str,
        period: &str,
        refresh: bool,
    ) -> Result<CloudCostRecord, AppError> {
        validate_cloud_period(period)?;
        let account = self.resolve_cloud_account(account_ref).await?;
        if !refresh {
            if let Some(cached) = self.cloud_store.get_cost(&account.id, period).await? {
                return Ok(cached);
            }
        }
        let provider = self.cloud_provider(&account.provider).ok_or_else(|| {
            AppError::InvalidInput(format!(
                "unsupported provider '{}' for account '{}'",
                account.provider, account.name
            ))
        })?;
        let creds = self.load_cloud_credentials(&account).await?;
        let summary = provider
            .get_costs(&creds, period, account.regions.first().map(String::as_str))
            .await?;
        let record = CloudCostRecord::from_summary(&account.id, summary);
        self.cloud_store.save_cost(&account.id, &record).await?;
        self.events.publish(DomainEvent::CloudCostFetched {
            account_id: account.id.clone(),
            period: record.period.clone(),
            total: record.total,
        });
        Ok(record)
    }
}

fn cloud_secret_ref(account_id: &str) -> String {
    format!("cloud:{account_id}:secret")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use domain::AuthMethod;
    use std::collections::BTreeMap;

    fn host(name: &str, address: &str) -> Host {
        let now = Utc::now();
        Host {
            id: format!("id-{name}"),
            name: name.to_string(),
            address: address.to_string(),
            port: 22,
            username: "root".into(),
            auth: AuthMethod::Password {
                secret_ref: "x".into(),
            },
            tags: vec![],
            created_at: now,
            updated_at: now,
        }
    }

    fn instance(name: &str, public_ip: Option<&str>, private_ip: Option<&str>) -> CloudInstance {
        CloudInstance {
            provider: "aliyun".into(),
            account_id: "acc".into(),
            instance_id: format!("i-{name}"),
            name: name.to_string(),
            region: "cn-hangzhou".into(),
            zone: None,
            instance_type: None,
            status: "Running".into(),
            public_ip: public_ip.map(str::to_string),
            private_ip: private_ip.map(str::to_string),
            os_name: None,
            tags: BTreeMap::new(),
            fetched_at: Utc::now(),
        }
    }

    #[test]
    fn links_by_public_ip_then_private_ip_then_name() {
        let hosts = vec![host("web", "47.1.2.3"), host("inner", "10.0.0.5"), host("api", "10.9.9.9")];
        let by_public = link_instance_to_host(&instance("x", Some("47.1.2.3"), None), &hosts).unwrap();
        assert_eq!(by_public.0.name, "web");
        assert_eq!(by_public.1, "public_ip");

        let by_private =
            link_instance_to_host(&instance("x", Some("1.1.1.1"), Some("10.0.0.5")), &hosts).unwrap();
        assert_eq!(by_private.0.name, "inner");
        assert_eq!(by_private.1, "private_ip");

        let by_name = link_instance_to_host(&instance("api", None, None), &hosts).unwrap();
        assert_eq!(by_name.0.name, "api");
        assert_eq!(by_name.1, "name");

        let none = link_instance_to_host(&instance("orphan", Some("8.8.8.8"), None), &hosts);
        assert!(none.is_none());
    }

    #[test]
    fn validates_billing_period() {
        assert!(validate_cloud_period("2026-12").is_ok());
        assert!(validate_cloud_period("2026-01").is_ok());
        assert!(validate_cloud_period("2026-13").is_err());
        assert!(validate_cloud_period("2026-00").is_err());
        assert!(validate_cloud_period("2026-1").is_err());
        assert!(validate_cloud_period("abcd-12").is_err());
    }
}

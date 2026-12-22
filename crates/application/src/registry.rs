use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::{
    DomainEvent, Host, REGISTRY_PROVIDERS, RegistryConfig, RegistrySource, ServiceInstance,
};
use ports::RegistryProvider;
use serde::Serialize;
use uuid::Uuid;

use crate::{alert::AlertEvent, App, AppError};

/// Input for creating a registry connection. A source is a pure connection
/// (URL + optional auth); namespaces and groups are discovered on sync.
#[derive(Debug, Clone)]
pub struct NewRegistrySource {
    pub name: String,
    pub provider: String,
    pub server_url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

/// Partial update for an existing registry connection.
///
/// Credential rules:
/// - `username = Some("")` clears the username and removes the stored password;
/// - `password = Some(..)` sets a new password (username is required);
/// - `password = None` keeps the existing password when the resulting source
///   had a username before; adding a username without a password is an error.
#[derive(Debug, Clone, Default)]
pub struct RegistrySourceUpdate {
    pub name: Option<String>,
    pub provider: Option<String>,
    pub server_url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
}

/// Connection parameters for testing an unsaved/modified registry source.
/// `username = Some("")` means no auth; `None` reuses the existing username.
/// `password = None` reuses the stored password of `existing_id` when an auth
/// username is present.
#[derive(Debug, Clone, Default)]
pub struct TestRegistrySourceInput {
    pub existing_id: Option<String>,
    pub provider: String,
    pub server_url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistrySyncResult {
    pub source_id: String,
    pub source_name: String,
    pub provider: String,
    pub server_url: String,
    pub namespaces: Vec<String>,
    pub service_count: usize,
    pub instance_count: usize,
    pub healthy_count: usize,
    pub config_count: usize,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServiceInstanceWithLink {
    #[serde(flatten)]
    pub instance: ServiceInstance,
    pub linked_host_id: Option<String>,
    pub linked_host_name: Option<String>,
    pub link_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServiceSummary {
    pub registry_id: String,
    pub registry_name: String,
    pub namespace: String,
    pub group: String,
    pub service: String,
    pub instance_count: usize,
    pub healthy_count: usize,
}

/// Normalize a Nacos server URL: require http(s), strip trailing `/` and a
/// trailing `/nacos` (so users can paste either console URL or API base).
pub(crate) fn normalize_registry_url(raw: &str) -> Result<String, AppError> {
    let mut url = raw.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(AppError::InvalidInput(format!(
            "registry server_url must start with http:// or https://, got '{raw}'"
        )));
    }
    if let Some(stripped) = url.strip_suffix("/nacos") {
        url = stripped.trim_end_matches('/').to_string();
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or("");
    if rest.trim_matches('/').is_empty() {
        return Err(AppError::InvalidInput(format!(
            "registry server_url has no host: '{raw}'"
        )));
    }
    Ok(url)
}

pub(crate) fn link_service_instance_to_host<'a>(
    instance: &ServiceInstance,
    hosts: &'a [Host],
) -> Option<(&'a Host, &'static str)> {
    hosts
        .iter()
        .find(|host| host.address == instance.ip)
        .map(|host| (host, "ip"))
}

fn registry_password_ref(source_id: &str) -> String {
    format!("registry:{source_id}:password")
}

fn normalize_opt_username(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

impl App {
    fn registry_provider(&self, provider: &str) -> Option<Arc<dyn RegistryProvider>> {
        self.registry_providers
            .iter()
            .find(|p| p.provider() == provider)
            .cloned()
    }

    fn validate_registry_provider(&self, raw: &str) -> Result<String, AppError> {
        let provider = if raw.trim().is_empty() {
            "nacos".to_string()
        } else {
            raw.trim().to_lowercase()
        };
        if !REGISTRY_PROVIDERS.contains(&provider.as_str())
            || self.registry_provider(&provider).is_none()
        {
            return Err(AppError::InvalidInput(format!(
                "unsupported registry provider '{provider}' (expected one of: {})",
                REGISTRY_PROVIDERS.join(", ")
            )));
        }
        Ok(provider)
    }

    pub async fn add_registry_source(
        &self,
        input: NewRegistrySource,
    ) -> Result<RegistrySource, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "registry source name must not be empty".into(),
            ));
        }
        let provider = self.validate_registry_provider(&input.provider)?;
        let server_url = normalize_registry_url(&input.server_url)?;
        if self.registry_store.find_source_by_name(&name).await?.is_some() {
            return Err(AppError::InvalidInput(format!(
                "registry source name already exists: {name}"
            )));
        }
        let username = input.username.as_deref().and_then(normalize_opt_username);
        let password = input.password.filter(|p| !p.is_empty());
        if username.is_some() && password.is_none() {
            return Err(AppError::InvalidInput(
                "password is required when username is provided".into(),
            ));
        }
        if username.is_none() && password.is_some() {
            return Err(AppError::InvalidInput(
                "username is required when password is provided".into(),
            ));
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let source = RegistrySource {
            id: id.clone(),
            name,
            provider,
            server_url,
            username,
            created_at: now,
            updated_at: now,
        };
        if let Some(password) = password {
            self.vault
                .set(&registry_password_ref(&id), &password)
                .await?;
        }
        self.registry_store.save_source(&source).await?;
        self.events.publish(DomainEvent::RegistrySourceAdded {
            source_id: id,
            name: source.name.clone(),
            provider: source.provider.clone(),
        });
        Ok(source)
    }

    pub async fn update_registry_source(
        &self,
        reference: &str,
        input: RegistrySourceUpdate,
    ) -> Result<RegistrySource, AppError> {
        let existing = self.resolve_registry_source(reference).await?;
        let name = match input.name {
            Some(v) => v.trim().to_string(),
            None => existing.name.clone(),
        };
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "registry source name must not be empty".into(),
            ));
        }
        let provider = match input.provider {
            Some(v) => self.validate_registry_provider(&v)?,
            None => existing.provider.clone(),
        };
        let server_url = match input.server_url {
            Some(v) => normalize_registry_url(&v)?,
            None => existing.server_url.clone(),
        };
        if name != existing.name {
            if let Some(other) = self.registry_store.find_source_by_name(&name).await? {
                if other.id != existing.id {
                    return Err(AppError::InvalidInput(format!(
                        "registry source name already exists: {name}"
                    )));
                }
            }
        }
        let username = match input.username {
            Some(raw) => normalize_opt_username(&raw),
            None => existing.username.clone(),
        };
        if let Some(password) = &input.password {
            if password.is_empty() {
                return Err(AppError::InvalidInput(
                    "password must not be empty".into(),
                ));
            }
        }
        if username.is_none() && input.password.as_ref().is_some_and(|p| !p.is_empty()) {
            return Err(AppError::InvalidInput(
                "username is required when password is provided".into(),
            ));
        }
        if let Some(password) = &input.password {
            self.vault
                .set(&registry_password_ref(&existing.id), password)
                .await?;
        } else if username.is_some() && existing.username.is_none() {
            return Err(AppError::InvalidInput(
                "password is required when username is provided".into(),
            ));
        }
        let source = RegistrySource {
            id: existing.id.clone(),
            name,
            provider,
            server_url,
            username,
            created_at: existing.created_at,
            updated_at: Utc::now(),
        };
        self.registry_store.save_source(&source).await?;
        if source.username.is_none() {
            let _ = self
                .vault
                .delete(&registry_password_ref(&source.id))
                .await;
        }
        self.events.publish(DomainEvent::RegistrySourceUpdated {
            source_id: source.id.clone(),
            name: source.name.clone(),
            provider: source.provider.clone(),
        });
        Ok(source)
    }

    pub async fn list_registry_sources(&self) -> Result<Vec<RegistrySource>, AppError> {
        Ok(self.registry_store.list_sources().await?)
    }

    pub async fn resolve_registry_source(
        &self,
        reference: &str,
    ) -> Result<RegistrySource, AppError> {
        if let Some(source) = self.registry_store.get_source(reference).await? {
            return Ok(source);
        }
        if let Some(source) = self.registry_store.find_source_by_name(reference).await? {
            return Ok(source);
        }
        Err(AppError::NotFound(format!(
            "registry source '{reference}'"
        )))
    }

    pub async fn remove_registry_source(
        &self,
        reference: &str,
    ) -> Result<RegistrySource, AppError> {
        let source = self.resolve_registry_source(reference).await?;
        self.registry_store.delete_source(&source.id).await?;
        let _ = self
            .vault
            .delete(&registry_password_ref(&source.id))
            .await;
        self.events.publish(DomainEvent::RegistrySourceRemoved {
            source_id: source.id.clone(),
            name: source.name.clone(),
        });
        Ok(source)
    }

    /// Test a saved registry connection.
    pub async fn test_registry_source(&self, reference: &str) -> Result<String, AppError> {
        let source = self.resolve_registry_source(reference).await?;
        let provider = self.registry_provider(&source.provider).ok_or_else(|| {
            AppError::InvalidInput(format!(
                "unsupported registry provider '{}' for source '{}'",
                source.provider, source.name
            ))
        })?;
        let password = match &source.username {
            Some(_) => self
                .vault
                .get(&registry_password_ref(&source.id))
                .await?,
            None => None,
        };
        Ok(provider
            .test_connection(&source, password.as_deref())
            .await?)
    }

    /// Test connection parameters from a form before (or without) saving.
    pub async fn test_registry_source_draft(
        &self,
        input: TestRegistrySourceInput,
    ) -> Result<String, AppError> {
        let provider_name = self.validate_registry_provider(&input.provider)?;
        let provider = self.registry_provider(&provider_name).ok_or_else(|| {
            AppError::InvalidInput(format!("unsupported registry provider '{provider_name}'"))
        })?;
        let server_url = normalize_registry_url(&input.server_url)?;
        let existing = match input.existing_id.as_deref() {
            Some(reference) => Some(self.resolve_registry_source(reference).await?),
            None => None,
        };
        let username = match input.username {
            Some(raw) => normalize_opt_username(&raw),
            None => existing.as_ref().and_then(|s| s.username.clone()),
        };
        let password = match input.password {
            Some(p) if !p.is_empty() => {
                if username.is_none() {
                    return Err(AppError::InvalidInput(
                        "username is required when password is provided".into(),
                    ));
                }
                Some(p)
            }
            _ => {
                if username.is_some() {
                    match &existing {
                        Some(existing) if existing.username.is_some() => self
                            .vault
                            .get(&registry_password_ref(&existing.id))
                            .await?,
                        _ => {
                            return Err(AppError::InvalidInput(
                                "password is required when username is provided".into(),
                            ));
                        }
                    }
                } else {
                    None
                }
            }
        };
        let now = Utc::now();
        let source = RegistrySource {
            id: existing
                .as_ref()
                .map(|s| s.id.clone())
                .unwrap_or_else(|| "draft".to_string()),
            name: existing
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "draft".to_string()),
            provider: provider_name,
            server_url,
            username,
            created_at: now,
            updated_at: now,
        };
        Ok(provider
            .test_connection(&source, password.as_deref())
            .await?)
    }

    pub async fn sync_registry(
        &self,
        source_ref: Option<&str>,
    ) -> Result<Vec<RegistrySyncResult>, AppError> {
        let sources = match source_ref {
            Some(reference) => vec![self.resolve_registry_source(reference).await?],
            None => self.list_registry_sources().await?,
        };
        let mut results = Vec::new();
        for source in sources {
            let provider = self.registry_provider(&source.provider).ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "unsupported registry provider '{}' for source '{}'",
                    source.provider, source.name
                ))
            })?;
            let password = match &source.username {
                Some(_) => self
                    .vault
                    .get(&registry_password_ref(&source.id))
                    .await?,
                None => None,
            };
            let previous = self.registry_store.list_instances(Some(&source.id)).await?;
            let mut instances = provider
                .list_instances(&source, password.as_deref())
                .await?;
            for instance in &mut instances {
                instance.registry_id = source.id.clone();
            }
            self.registry_store
                .replace_instances(&source.id, &instances)
                .await?;
            let mut configs = provider
                .list_configs(&source, password.as_deref())
                .await
                .unwrap_or_default();
            for config in &mut configs {
                config.registry_id = source.id.clone();
            }
            self.registry_store
                .replace_configs(&source.id, &configs)
                .await?;
            let config_count = configs.len();
            {
                let key_of = |i: &ServiceInstance| {
                    format!(
                        "{}:{}:{}:{}:{}",
                        i.namespace, i.group, i.service, i.ip, i.port
                    )
                };
                let previous_healthy: BTreeMap<String, bool> = previous
                    .iter()
                    .map(|i| (key_of(i), i.healthy))
                    .collect();
                let mut newly_unhealthy: Vec<String> = Vec::new();
                let mut recovered: Vec<String> = Vec::new();
                for instance in &instances {
                    let key = key_of(instance);
                    let previous_state = previous_healthy.get(&key).copied();
                    if !instance.healthy && previous_state != Some(false) {
                        newly_unhealthy.push(key.clone());
                    }
                    if instance.healthy && previous_state == Some(false) {
                        recovered.push(key);
                    }
                }
                if !newly_unhealthy.is_empty() || !recovered.is_empty() {
                    let _ = self
                        .trigger_alert(AlertEvent {
                            event_type: "registry_health_changed".to_string(),
                            severity: if newly_unhealthy.is_empty() {
                                "info".to_string()
                            } else {
                                "warning".to_string()
                            },
                            title: format!("注册中心健康变化：{}", source.name),
                            message: format!(
                                "异常 {} 个：{}；恢复 {} 个：{}",
                                newly_unhealthy.len(),
                                if newly_unhealthy.is_empty() {
                                    "-".to_string()
                                } else {
                                    newly_unhealthy.join(", ")
                                },
                                recovered.len(),
                                if recovered.is_empty() {
                                    "-".to_string()
                                } else {
                                    recovered.join(", ")
                                }
                            ),
                            dedup_key: format!(
                                "registry_health_changed:{}:{}:{}",
                                source.id,
                                newly_unhealthy.join(","),
                                recovered.join(",")
                            ),
                        })
                        .await;
                }
            }
            let service_keys: BTreeSet<(String, String, String)> = instances
                .iter()
                .map(|i| (i.namespace.clone(), i.group.clone(), i.service.clone()))
                .collect();
            let namespaces: Vec<String> = instances
                .iter()
                .map(|i| i.namespace.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let healthy_count = instances.iter().filter(|i| i.healthy).count();
            let fetched_at = Utc::now();
            self.events.publish(DomainEvent::RegistrySyncCompleted {
                source_id: source.id.clone(),
                service_count: service_keys.len(),
                instance_count: instances.len(),
            });
            results.push(RegistrySyncResult {
                source_id: source.id.clone(),
                source_name: source.name.clone(),
                provider: source.provider.clone(),
                server_url: source.server_url.clone(),
                namespaces,
                service_count: service_keys.len(),
                instance_count: instances.len(),
                healthy_count,
                config_count,
                fetched_at,
            });
        }
        Ok(results)
    }

    pub async fn list_registry_configs(
        &self,
        source_ref: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<Vec<RegistryConfig>, AppError> {
        let registry_id = match source_ref {
            Some(reference) => Some(self.resolve_registry_source(reference).await?.id),
            None => None,
        };
        let namespace = namespace.map(str::trim).filter(|ns| !ns.is_empty());
        Ok(self
            .registry_store
            .list_configs(registry_id.as_deref(), namespace)
            .await?)
    }

    pub async fn list_registry_instances(
        &self,
        source_ref: Option<&str>,
    ) -> Result<Vec<ServiceInstanceWithLink>, AppError> {
        let registry_id = match source_ref {
            Some(reference) => Some(self.resolve_registry_source(reference).await?.id),
            None => None,
        };
        let instances = self
            .registry_store
            .list_instances(registry_id.as_deref())
            .await?;
        let hosts = self.hosts.list().await?;
        Ok(instances
            .into_iter()
            .map(|instance| {
                let link = link_service_instance_to_host(&instance, &hosts);
                let linked_host_id = link.as_ref().map(|(h, _)| h.id.clone());
                let linked_host_name = link.as_ref().map(|(h, _)| h.name.clone());
                let link_reason = link.as_ref().map(|(_, r)| (*r).to_string());
                ServiceInstanceWithLink {
                    instance,
                    linked_host_id,
                    linked_host_name,
                    link_reason,
                }
            })
            .collect())
    }

    pub async fn list_registry_services(
        &self,
        source_ref: Option<&str>,
    ) -> Result<Vec<ServiceSummary>, AppError> {
        let sources = self.list_registry_sources().await?;
        let registry_id = match source_ref {
            Some(reference) => Some(self.resolve_registry_source(reference).await?.id),
            None => None,
        };
        let instances = self
            .registry_store
            .list_instances(registry_id.as_deref())
            .await?;
        let names: BTreeMap<&str, &str> = sources
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_str()))
            .collect();
        let mut summary: BTreeMap<(String, String, String, String), (usize, usize)> = BTreeMap::new();
        for instance in &instances {
            let entry = summary
                .entry((
                    instance.registry_id.clone(),
                    instance.namespace.clone(),
                    instance.group.clone(),
                    instance.service.clone(),
                ))
                .or_insert((0, 0));
            entry.0 += 1;
            if instance.healthy {
                entry.1 += 1;
            }
        }
        Ok(summary
            .into_iter()
            .map(|((registry_id, namespace, group, service), (instance_count, healthy_count))| {
                ServiceSummary {
                    registry_name: names
                        .get(registry_id.as_str())
                        .copied()
                        .unwrap_or(&registry_id)
                        .to_string(),
                    registry_id,
                    namespace,
                    group,
                    service,
                    instance_count,
                    healthy_count,
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_registry_urls() {
        assert_eq!(
            normalize_registry_url("http://127.0.0.1:8848/").unwrap(),
            "http://127.0.0.1:8848"
        );
        assert_eq!(
            normalize_registry_url("http://127.0.0.1:8848/nacos/").unwrap(),
            "http://127.0.0.1:8848"
        );
        assert_eq!(
            normalize_registry_url("https://nacos.example.com/nacos").unwrap(),
            "https://nacos.example.com"
        );
        assert!(normalize_registry_url("127.0.0.1:8848").is_err());
        assert!(normalize_registry_url("http://").is_err());
        assert!(normalize_registry_url("http:///nacos").is_err());
    }
}

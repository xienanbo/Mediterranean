use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use domain::{AuthMethod, CloudAccount, CloudInstance, DomainEvent, Host};
use ports::SshTarget;
use uuid::Uuid;

use crate::{alert::AlertEvent, App, AppError};

/// Input for creating a host. Secrets (password / key passphrase) are stored
/// in the vault; only references are persisted with the host.
#[derive(Debug, Clone)]
pub struct NewHost {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub identity_file: Option<String>,
    pub passphrase: Option<String>,
    pub tags: Vec<String>,
}

/// Partial update for an existing host.
///
/// Credential rules:
/// - `password = Some(..)` switches the host to password auth and stores the
///   new secret in the vault;
/// - `identity_file = Some(..)` switches the host to private-key auth;
/// - both `None` keeps the existing credential unchanged (a `passphrase` may
///   still be added/updated for an existing key credential);
/// - switching auth kinds removes stale vault entries for the host.
#[derive(Debug, Clone, Default)]
pub struct HostUpdate {
    pub name: Option<String>,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub identity_file: Option<String>,
    pub passphrase: Option<String>,
    pub tags: Option<Vec<String>>,
}

/// Connection parameters for testing an unsaved/modified host from a form.
/// When no secret is supplied, credentials of `existing_id` are reused.
#[derive(Debug, Clone, Default)]
pub struct TestHostInput {
    pub existing_id: Option<String>,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub identity_file: Option<String>,
    pub passphrase: Option<String>,
}

fn validate_host_fields(
    name: &str,
    address: &str,
    username: &str,
    port: u16,
) -> Result<(), AppError> {
    if name.is_empty() {
        return Err(AppError::InvalidInput("host name must not be empty".into()));
    }
    if address.is_empty() {
        return Err(AppError::InvalidInput(
            "host address must not be empty".into(),
        ));
    }
    if username.is_empty() {
        return Err(AppError::InvalidInput(
            "username must not be empty".into(),
        ));
    }
    if port == 0 {
        return Err(AppError::InvalidInput("port must be 1-65535".into()));
    }
    Ok(())
}

fn auth_secret_refs(auth: &AuthMethod) -> BTreeSet<String> {
    match auth {
        AuthMethod::Password { secret_ref } => BTreeSet::from([secret_ref.clone()]),
        AuthMethod::PrivateKey { passphrase_ref, .. } => passphrase_ref.iter().cloned().collect(),
        AuthMethod::None => BTreeSet::new(),
    }
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    tags.into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

impl App {
    pub async fn add_host(&self, input: NewHost) -> Result<Host, AppError> {
        let name = input.name.trim().to_string();
        let address = input.address.trim().to_string();
        let username = input.username.trim().to_string();
        validate_host_fields(&name, &address, &username, input.port)?;
        if input.password.is_some() && input.identity_file.is_some() {
            return Err(AppError::InvalidInput(
                "provide either password or identity_file, not both".into(),
            ));
        }
        if input.password.is_none() && input.identity_file.is_none() {
            return Err(AppError::InvalidInput(
                "either password or identity_file is required".into(),
            ));
        }
        if self.hosts.find_by_name(&name).await?.is_some() {
            return Err(AppError::InvalidInput(format!(
                "host name already exists: {name}"
            )));
        }

        let id = Uuid::new_v4().to_string();
        let auth = if let Some(password) = input.password {
            let secret_ref = format!("host:{id}:password");
            self.vault.set(&secret_ref, &password).await?;
            AuthMethod::Password { secret_ref }
        } else {
            let path = input.identity_file.unwrap_or_default();
            let passphrase_ref = match input.passphrase {
                Some(passphrase) if !passphrase.is_empty() => {
                    let secret_ref = format!("host:{id}:passphrase");
                    self.vault.set(&secret_ref, &passphrase).await?;
                    Some(secret_ref)
                }
                _ => None,
            };
            AuthMethod::PrivateKey {
                path,
                passphrase_ref,
            }
        };

        let now = Utc::now();
        let host = Host {
            id: id.clone(),
            name,
            address,
            port: input.port,
            username,
            auth,
            tags: normalize_tags(input.tags),
            managed_by: None,
            cloud_account_id: None,
            cloud_provider: None,
            cloud_instance_id: None,
            created_at: now,
            updated_at: now,
        };
        self.hosts.save(&host).await?;
        self.events.publish(DomainEvent::HostAdded {
            host_id: id,
            name: host.name.clone(),
        });
        Ok(host)
    }

    pub async fn update_host(
        &self,
        reference: &str,
        input: HostUpdate,
    ) -> Result<Host, AppError> {
        let existing = self.resolve_host(reference).await?;
        let name = match input.name {
            Some(v) => v.trim().to_string(),
            None => existing.name.clone(),
        };
        let address = match input.address {
            Some(v) => v.trim().to_string(),
            None => existing.address.clone(),
        };
        let username = match input.username {
            Some(v) => v.trim().to_string(),
            None => existing.username.clone(),
        };
        let port = input.port.unwrap_or(existing.port);
        validate_host_fields(&name, &address, &username, port)?;

        if input.password.is_some() && input.identity_file.is_some() {
            return Err(AppError::InvalidInput(
                "provide either password or identity_file, not both".into(),
            ));
        }
        if let Some(password) = &input.password {
            if password.is_empty() {
                return Err(AppError::InvalidInput(
                    "password must not be empty".into(),
                ));
            }
        }
        if let Some(path) = &input.identity_file {
            if path.trim().is_empty() {
                return Err(AppError::InvalidInput(
                    "identity_file must not be empty".into(),
                ));
            }
        }
        if name != existing.name {
            if let Some(other) = self.hosts.find_by_name(&name).await? {
                if other.id != existing.id {
                    return Err(AppError::InvalidInput(format!(
                        "host name already exists: {name}"
                    )));
                }
            }
        }

        let id = existing.id.clone();
        let auth = if let Some(password) = input.password {
            let secret_ref = format!("host:{id}:password");
            self.vault.set(&secret_ref, &password).await?;
            AuthMethod::Password { secret_ref }
        } else if let Some(raw_path) = input.identity_file {
            let key_path = raw_path.trim().to_string();
            let passphrase_ref = match input.passphrase {
                Some(passphrase) if !passphrase.is_empty() => {
                    let secret_ref = format!("host:{id}:passphrase");
                    self.vault.set(&secret_ref, &passphrase).await?;
                    Some(secret_ref)
                }
                Some(_) => None,
                None => match &existing.auth {
                    AuthMethod::PrivateKey {
                        path,
                        passphrase_ref,
                    } if path == &key_path => passphrase_ref.clone(),
                    _ => None,
                },
            };
            AuthMethod::PrivateKey {
                path: key_path,
                passphrase_ref,
            }
        } else {
            match &existing.auth {
                AuthMethod::Password { .. } => existing.auth.clone(),
                AuthMethod::PrivateKey { path, passphrase_ref } => {
                    let passphrase_ref = match input.passphrase {
                        Some(passphrase) if !passphrase.is_empty() => {
                            let secret_ref = format!("host:{id}:passphrase");
                            self.vault.set(&secret_ref, &passphrase).await?;
                            Some(secret_ref)
                        }
                        Some(_) => None,
                        None => passphrase_ref.clone(),
                    };
                    AuthMethod::PrivateKey {
                        path: path.clone(),
                        passphrase_ref,
                    }
                }
                AuthMethod::None => existing.auth.clone(),
            }
        };

        let tags = match input.tags {
            Some(tags) => normalize_tags(tags),
            None => existing.tags.clone(),
        };
        let host = Host {
            id: id.clone(),
            name,
            address,
            port,
            username,
            auth,
            tags,
            managed_by: existing.managed_by.clone(),
            cloud_account_id: existing.cloud_account_id.clone(),
            cloud_provider: existing.cloud_provider.clone(),
            cloud_instance_id: existing.cloud_instance_id.clone(),
            created_at: existing.created_at,
            updated_at: Utc::now(),
        };
        self.hosts.save(&host).await?;

        let old_refs = auth_secret_refs(&existing.auth);
        let new_refs = auth_secret_refs(&host.auth);
        for stale in old_refs.difference(&new_refs) {
            let _ = self.vault.delete(stale).await;
        }

        self.events.publish(DomainEvent::HostUpdated {
            host_id: id,
            name: host.name.clone(),
        });
        Ok(host)
    }

    pub async fn list_hosts(&self) -> Result<Vec<Host>, AppError> {
        Ok(self.hosts.list().await?)
    }

    /// Resolve a host by id first, then by unique name.
    pub async fn resolve_host(&self, reference: &str) -> Result<Host, AppError> {
        if let Some(host) = self.hosts.get(reference).await? {
            return Ok(host);
        }
        if let Some(host) = self.hosts.find_by_name(reference).await? {
            return Ok(host);
        }
        Err(AppError::NotFound(format!("host '{reference}'")))
    }

    pub async fn remove_host(&self, reference: &str) -> Result<Host, AppError> {
        let host = self.resolve_host(reference).await?;
        if host.is_cloud_managed() {
            return Err(AppError::InvalidInput(format!(
                "host '{}' was auto-created from cloud sync and cannot be removed; edit it to configure SSH credentials instead",
                host.name
            )));
        }
        self.hosts.delete(&host.id).await?;
        // Best-effort cleanup of credentials belonging to the host.
        for secret_ref in auth_secret_refs(&host.auth) {
            let _ = self.vault.delete(&secret_ref).await;
        }
        self.events.publish(DomainEvent::HostRemoved {
            host_id: host.id.clone(),
        });
        Ok(host)
    }

    /// Connect to the host and verify/record its key. Returns the fingerprint.
    pub async fn test_connection(&self, reference: &str) -> Result<String, AppError> {
        let host = self.resolve_host(reference).await?;
        let target = self.build_target(&host).await?;
        match self.transport.test(&target).await {
            Ok(fingerprint) => {
                self.events.publish(DomainEvent::HostConnectionTested {
                    host_id: host.id.clone(),
                    ok: true,
                    message: fingerprint.clone(),
                });
                Ok(fingerprint)
            }
            Err(err) => {
                let message = err.to_string();
                self.events.publish(DomainEvent::HostConnectionTested {
                    host_id: host.id.clone(),
                    ok: false,
                    message: message.clone(),
                });
                let (event_type, severity) = if matches!(err, ports::PortError::HostKey(_)) {
                    ("host_key_error", "critical")
                } else {
                    ("host_connection_failed", "warning")
                };
                let _ = self
                    .trigger_alert(AlertEvent {
                        event_type: event_type.to_string(),
                        severity: severity.to_string(),
                        title: format!("主机连接异常：{}", host.name),
                        message: message.clone(),
                        dedup_key: format!("{event_type}:{}", host.id),
                    })
                    .await;
                Err(err.into())
            }
        }
    }

    /// Test connection parameters from a form before (or without) saving.
    /// Reuses the stored credential of `existing_id` when no new credential
    /// is provided, so editing a host does not require re-entering secrets.
    pub async fn test_connection_draft(
        &self,
        input: TestHostInput,
    ) -> Result<String, AppError> {
        let address = input.address.trim().to_string();
        let username = input.username.trim().to_string();
        if address.is_empty() {
            return Err(AppError::InvalidInput(
                "host address must not be empty".into(),
            ));
        }
        if username.is_empty() {
            return Err(AppError::InvalidInput(
                "username must not be empty".into(),
            ));
        }
        if input.port == 0 {
            return Err(AppError::InvalidInput("port must be 1-65535".into()));
        }
        if input.password.is_some() && input.identity_file.is_some() {
            return Err(AppError::InvalidInput(
                "provide either password or identity_file, not both".into(),
            ));
        }

        let target = if let Some(password) = input.password {
            if password.is_empty() {
                return Err(AppError::InvalidInput(
                    "password must not be empty".into(),
                ));
            }
            SshTarget {
                address,
                port: input.port,
                username,
                password: Some(password),
                private_key_path: None,
                private_key_passphrase: None,
            }
        } else if let Some(raw_path) = input.identity_file {
            let key_path = raw_path.trim().to_string();
            if key_path.is_empty() {
                return Err(AppError::InvalidInput(
                    "identity_file must not be empty".into(),
                ));
            }
            let mut passphrase = input.passphrase.filter(|p| !p.is_empty());
            if passphrase.is_none() {
                if let Some(existing_ref) = input.existing_id.as_deref() {
                    if let Ok(existing) = self.resolve_host(existing_ref).await {
                        if let AuthMethod::PrivateKey {
                            path,
                            passphrase_ref: Some(secret_ref),
                        } = &existing.auth
                        {
                            if path == &key_path {
                                passphrase = self.vault.get(secret_ref).await?;
                            }
                        }
                    }
                }
            }
            SshTarget {
                address,
                port: input.port,
                username,
                password: None,
                private_key_path: Some(key_path),
                private_key_passphrase: passphrase,
            }
        } else if let Some(existing_ref) = input.existing_id.as_deref() {
            let existing = self.resolve_host(existing_ref).await?;
            let mut target = self.build_target(&existing).await?;
            target.address = address;
            target.port = input.port;
            target.username = username;
            if let Some(passphrase) = input.passphrase.filter(|p| !p.is_empty()) {
                if target.private_key_path.is_some() {
                    target.private_key_passphrase = Some(passphrase);
                }
            }
            target
        } else {
            return Err(AppError::InvalidInput(
                "either password or identity_file is required".into(),
            ));
        };

        Ok(self.transport.test(&target).await?)
    }

    /// Resolve the host's secret refs into concrete SSH parameters.
    pub(crate) async fn build_target(&self, host: &Host) -> Result<SshTarget, AppError> {
        match &host.auth {
            AuthMethod::Password { secret_ref } => {
                let password = self.vault.get(secret_ref).await?.ok_or_else(|| {
                    AppError::Vault(format!(
                        "missing credential '{secret_ref}' for host '{}'",
                        host.name
                    ))
                })?;
                Ok(SshTarget {
                    address: host.address.clone(),
                    port: host.port,
                    username: host.username.clone(),
                    password: Some(password),
                    private_key_path: None,
                    private_key_passphrase: None,
                })
            }
            AuthMethod::None => Err(AppError::Vault(format!(
                "host '{}' was auto-created from cloud sync and has no SSH credential yet; edit the host to set a password or private key",
                host.name
            ))),
            AuthMethod::PrivateKey {
                path,
                passphrase_ref,
            } => {
                let passphrase = match passphrase_ref {
                    Some(secret_ref) => self.vault.get(secret_ref).await?,
                    None => None,
                };
                Ok(SshTarget {
                    address: host.address.clone(),
                    port: host.port,
                    username: host.username.clone(),
                    password: None,
                    private_key_path: Some(path.clone()),
                    private_key_passphrase: passphrase,
                })
            }
        }
    }

    /// Ensure every synced cloud instance has a corresponding host entry.
    /// Auto-created hosts are marked `managed_by=cloud` and cannot be removed.
    pub async fn reconcile_cloud_hosts(&self) -> Result<usize, AppError> {
        let accounts = self.cloud_store.list_accounts().await?;
        let mut created = 0;
        for account in accounts {
            let instances = self
                .cloud_store
                .list_instances(Some(&account.id))
                .await?;
            created += self
                .reconcile_cloud_hosts_for_account(&account, &instances)
                .await?;
        }
        Ok(created)
    }

    /// Reconcile cloud-managed workbench hosts for one cloud account.
    pub(crate) async fn reconcile_cloud_hosts_for_account(
        &self,
        account: &CloudAccount,
        instances: &[CloudInstance],
    ) -> Result<usize, AppError> {
        let hosts = self.hosts.list().await?;
        let mut managed: BTreeMap<(String, String), Host> = BTreeMap::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for host in &hosts {
            names.insert(host.name.clone());
            if host.is_cloud_managed() {
                if let (Some(account_id), Some(instance_id)) = (
                    host.cloud_account_id.as_deref(),
                    host.cloud_instance_id.as_deref(),
                ) {
                    managed.insert(
                        (account_id.to_string(), instance_id.to_string()),
                        host.clone(),
                    );
                }
            }
        }
        let mut created = 0usize;
        for instance in instances {
            let address = instance
                .public_ip
                .clone()
                .filter(|ip| !ip.trim().is_empty())
                .or_else(|| {
                    instance
                        .private_ip
                        .clone()
                        .filter(|ip| !ip.trim().is_empty())
                })
                .unwrap_or_default();
            if address.is_empty() {
                continue;
            }
            let key = (instance.account_id.clone(), instance.instance_id.clone());
            if let Some(existing) = managed.remove(&key) {
                let mut updated = existing.clone();
                let mut changed = false;
                if updated.address != address {
                    updated.address = address;
                    changed = true;
                }
                if updated.cloud_provider.as_deref() != Some(account.provider.as_str()) {
                    updated.cloud_provider = Some(account.provider.clone());
                    changed = true;
                }
                if updated.managed_by.as_deref() != Some("cloud") {
                    updated.managed_by = Some("cloud".to_string());
                    changed = true;
                }
                if changed {
                    updated.updated_at = Utc::now();
                    self.hosts.save(&updated).await?;
                }
                continue;
            }
            let raw_name = instance.name.trim().to_string();
            let base = if raw_name.is_empty() {
                instance
                    .instance_id
                    .chars()
                    .take(12)
                    .collect::<String>()
            } else {
                raw_name
            };
            let mut name = base.clone();
            if names.contains(&name) {
                name = format!("{base} ({})", account.name);
            }
            let mut suffix = 2;
            while names.contains(&name) {
                name = format!("{base}-{suffix}");
                suffix += 1;
            }
            names.insert(name.clone());
            let now = Utc::now();
            let host = Host {
                id: Uuid::new_v4().to_string(),
                name,
                address,
                port: 22,
                username: "root".to_string(),
                auth: AuthMethod::None,
                tags: vec![
                    "cloud".to_string(),
                    account.provider.clone(),
                    instance.region.clone(),
                    "auto".to_string(),
                ],
                managed_by: Some("cloud".to_string()),
                cloud_account_id: Some(account.id.clone()),
                cloud_provider: Some(account.provider.clone()),
                cloud_instance_id: Some(instance.instance_id.clone()),
                created_at: now,
                updated_at: now,
            };
            self.hosts.save(&host).await?;
            created += 1;
        }
        // Managed hosts whose instances disappeared from this account are
        // removed automatically; user hosts are never touched.
        for host in managed.values() {
            if host.cloud_account_id.as_deref() == Some(account.id.as_str()) {
                let _ = self.hosts.delete(&host.id).await;
                for secret_ref in auth_secret_refs(&host.auth) {
                    let _ = self.vault.delete(&secret_ref).await;
                }
            }
        }
        Ok(created)
    }

    /// Remove all cloud-managed hosts belonging to a deleted cloud account.
    pub(crate) async fn remove_cloud_hosts_for_account(
        &self,
        account_id: &str,
    ) -> Result<(), AppError> {
        let hosts = self.hosts.list().await?;
        for host in hosts {
            if host.is_cloud_managed()
                && host.cloud_account_id.as_deref() == Some(account_id)
            {
                let _ = self.hosts.delete(&host.id).await;
                for secret_ref in auth_secret_refs(&host.auth) {
                    let _ = self.vault.delete(&secret_ref).await;
                }
            }
        }
        Ok(())
    }
}

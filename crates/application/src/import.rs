use std::path::Path;

use serde::Serialize;

use crate::ssh_config::{default_ssh_config_path, expand_tilde, home_dir, parse_ssh_config};
use crate::{App, AppError, NewHost};

#[derive(Debug, Clone, Serialize)]
pub struct ImportSkip {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub path: String,
    pub total_entries: usize,
    pub added: Vec<String>,
    pub skipped: Vec<ImportSkip>,
}

impl App {
    /// Import hosts from a `~/.ssh/config`-style file. Without `path`, uses the
    /// current user's `~/.ssh/config`.
    pub async fn import_ssh_config(
        &self,
        path: Option<String>,
    ) -> Result<ImportSummary, AppError> {
        let config_path = match path {
            Some(raw) => {
                let expanded = expand_tilde(&raw);
                std::path::PathBuf::from(expanded)
            }
            None => default_ssh_config_path(),
        };
        let label = config_path.to_string_lossy().into_owned();
        if !config_path.is_file() {
            return Err(AppError::NotFound(format!("ssh config '{label}'")));
        }
        let content = std::fs::read_to_string(&config_path)
            .map_err(|e| AppError::InvalidInput(format!("read ssh config '{label}': {e}")))?;
        self.import_ssh_config_str(&content, &label).await
    }

    /// Core import logic, separated for testing.
    pub async fn import_ssh_config_str(
        &self,
        content: &str,
        label: &str,
    ) -> Result<ImportSummary, AppError> {
        let default_user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "root".to_string());
        let entries = parse_ssh_config(content, &default_user);
        let total_entries = entries.len();
        let mut added = Vec::new();
        let mut skipped = Vec::new();

        for entry in entries {
            let identity = match entry.identity_file {
                Some(path) => Some(path),
                None => default_identity_file(),
            };
            let Some(identity_file) = identity else {
                skipped.push(ImportSkip {
                    name: entry.alias,
                    reason: "no identity file configured or found (~/.ssh/id_ed25519|id_rsa|id_ecdsa)".into(),
                });
                continue;
            };
            if !Path::new(&identity_file).is_file() {
                skipped.push(ImportSkip {
                    name: entry.alias,
                    reason: format!("identity file not found: {identity_file}"),
                });
                continue;
            }
            let result = self
                .add_host(NewHost {
                    name: entry.alias.clone(),
                    address: entry.hostname,
                    port: entry.port,
                    username: entry.user,
                    password: None,
                    identity_file: Some(identity_file),
                    passphrase: None,
                    tags: vec!["ssh-config".to_string()],
                })
                .await;
            match result {
                Ok(_) => added.push(entry.alias),
                Err(AppError::InvalidInput(message)) if message.contains("already exists") => {
                    skipped.push(ImportSkip {
                        name: entry.alias,
                        reason: "host name already exists".into(),
                    });
                }
                Err(err) => skipped.push(ImportSkip {
                    name: entry.alias,
                    reason: err.to_string(),
                }),
            }
        }

        Ok(ImportSummary {
            path: label.to_string(),
            total_entries,
            added,
            skipped,
        })
    }
}

fn default_identity_file() -> Option<String> {
    let home = home_dir()?;
    for name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
        let candidate = home.join(".ssh").join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

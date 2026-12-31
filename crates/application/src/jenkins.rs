//! Jenkins use cases: server config, job sync, build history and resolving
//! the last successful release commit of a service/environment.

use std::time::{SystemTime, UNIX_EPOCH};

use domain::{split_job_name, JenkinsJob, JenkinsServer};
use ports::{JenkinsBuildInfo, JenkinsConn};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::{App, AppError};

pub struct NewJenkinsServer {
    pub name: String,
    pub url: String,
    pub username: String,
    pub token: String,
    /// Verify TLS certificates. Set to false only for self-signed Jenkins.
    pub verify_tls: bool,
}

pub struct UpdateJenkinsServer {
    pub name: String,
    pub url: String,
    pub username: String,
    /// `None` or empty keeps the stored API token.
    pub token: Option<String>,
    /// Verify TLS certificates. Set to false only for self-signed Jenkins.
    pub verify_tls: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct JenkinsSyncServerResult {
    pub server_id: String,
    pub server_name: String,
    pub jobs: usize,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct JenkinsSyncResult {
    pub servers: Vec<JenkinsSyncServerResult>,
    pub total_jobs: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct JenkinsLastSuccess {
    pub server_id: String,
    pub server_name: String,
    pub job: JenkinsJob,
    pub build: JenkinsBuildInfo,
    pub commit_sha: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn jenkins_token_ref(id: &str) -> String {
    format!("jenkins:{id}:token")
}

fn normalize_url(url: &str) -> Result<String, AppError> {
    let trimmed = url.trim().trim_end_matches('/').to_string();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(AppError::InvalidInput(format!(
            "jenkins url must start with http:// or https://, got '{url}'"
        )));
    }
    Ok(trimmed)
}

impl App {
    pub async fn add_jenkins_server(
        &self,
        input: NewJenkinsServer,
    ) -> Result<JenkinsServer, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("jenkins server name is required".into()));
        }
        let username = input.username.trim().to_string();
        if username.is_empty() {
            return Err(AppError::InvalidInput("jenkins username is required".into()));
        }
        let token = input.token.trim().to_string();
        if token.is_empty() {
            return Err(AppError::InvalidInput("jenkins api token is required".into()));
        }
        let url = normalize_url(&input.url)?;
        let existing = self.jenkins_store.list_jenkins_servers().await?;
        if existing
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "jenkins server '{name}' already exists"
            )));
        }
        let server = JenkinsServer {
            id: Uuid::new_v4().to_string(),
            name,
            url,
            username,
            verify_tls: input.verify_tls,
            created_at: now_ms(),
        };
        self.vault
            .set(&jenkins_token_ref(&server.id), &token)
            .await?;
        self.jenkins_store.save_jenkins_server(&server).await?;
        Ok(server)
    }

    pub async fn update_jenkins_server(
        &self,
        reference: &str,
        input: UpdateJenkinsServer,
    ) -> Result<JenkinsServer, AppError> {
        let existing = self.resolve_jenkins_server(reference).await?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("jenkins server name is required".into()));
        }
        let username = input.username.trim().to_string();
        if username.is_empty() {
            return Err(AppError::InvalidInput("jenkins username is required".into()));
        }
        let url = normalize_url(&input.url)?;
        let servers = self.jenkins_store.list_jenkins_servers().await?;
        if servers
            .iter()
            .any(|s| s.id != existing.id && s.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "jenkins server '{name}' already exists"
            )));
        }
        if let Some(token) = input
            .token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
        {
            self.vault
                .set(&jenkins_token_ref(&existing.id), &token)
                .await?;
        }
        let updated = JenkinsServer {
            id: existing.id,
            name,
            url,
            username,
            verify_tls: input.verify_tls,
            created_at: existing.created_at,
        };
        self.jenkins_store.save_jenkins_server(&updated).await?;
        Ok(updated)
    }

    pub async fn list_jenkins_servers(&self) -> Result<Vec<JenkinsServer>, AppError> {
        Ok(self.jenkins_store.list_jenkins_servers().await?)
    }

    pub async fn resolve_jenkins_server(&self, reference: &str) -> Result<JenkinsServer, AppError> {
        self.jenkins_store
            .get_jenkins_server(reference)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("jenkins server '{reference}'")))
    }

    pub async fn remove_jenkins_server(&self, reference: &str) -> Result<JenkinsServer, AppError> {
        let server = self.resolve_jenkins_server(reference).await?;
        self.jenkins_store
            .remove_jenkins_server(&server.id)
            .await?;
        let _ = self.vault.delete(&jenkins_token_ref(&server.id)).await;
        Ok(server)
    }

    pub(crate) async fn jenkins_conn(&self, server: &JenkinsServer) -> Result<JenkinsConn, AppError> {
        let token = self
            .vault
            .get(&jenkins_token_ref(&server.id))
            .await?
            .ok_or_else(|| {
                AppError::Vault(format!(
                    "missing jenkins token for server '{}'; remove and re-add the server",
                    server.name
                ))
            })?;
        Ok(JenkinsConn {
            url: server.url.clone(),
            username: server.username.clone(),
            token,
            verify_tls: server.verify_tls,
        })
    }

    pub async fn test_jenkins_server(&self, reference: &str) -> Result<String, AppError> {
        let server = self.resolve_jenkins_server(reference).await?;
        let conn = self.jenkins_conn(&server).await?;
        Ok(self.jenkins_api.test_connection(&conn).await?)
    }

    pub async fn test_jenkins_connection(
        &self,
        url: &str,
        username: &str,
        token: &str,
        verify_tls: bool,
    ) -> Result<String, AppError> {
        let conn = JenkinsConn {
            url: normalize_url(url)?,
            username: username.trim().to_string(),
            token: token.trim().to_string(),
            verify_tls,
        };
        Ok(self.jenkins_api.test_connection(&conn).await?)
    }

    pub async fn sync_jenkins(&self, server_ref: Option<&str>) -> Result<JenkinsSyncResult, AppError> {
        let servers = match server_ref {
            Some(reference) => vec![self.resolve_jenkins_server(reference).await?],
            None => self.jenkins_store.list_jenkins_servers().await?,
        };
        if servers.is_empty() {
            return Err(AppError::InvalidInput(
                "no jenkins server configured; add one with `jenkins server add` first".into(),
            ));
        }
        let mut results = Vec::new();
        let mut total_jobs = 0;
        for server in servers {
            let conn = self.jenkins_conn(&server).await?;
            let infos = self.jenkins_api.list_jobs(&conn).await?;
            let fetched_at = now_ms();
            let jobs: Vec<JenkinsJob> = infos
                .into_iter()
                .map(|info| {
                    let (service, environment) = split_job_name(&info.name);
                    JenkinsJob {
                        id: format!("{}:{}", server.id, info.full_name),
                        server_id: server.id.clone(),
                        name: info.name,
                        full_name: info.full_name,
                        group: info.group,
                        url: info.url,
                        color: info.color,
                        service,
                        environment,
                        last_build_number: info.last_build_number,
                        last_build_result: info.last_build_result,
                        last_success_number: info.last_success_number,
                        last_success_time: info.last_success_time,
                        last_success_duration_ms: info.last_success_duration_ms,
                        last_failure_number: info.last_failure_number,
                        last_failure_time: info.last_failure_time,
                        last_duration_ms: info.last_duration_ms,
                        synced_at: fetched_at,
                    }
                })
                .collect();
            let count = jobs.len();
            self.jenkins_store
                .replace_jenkins_jobs(&server.id, &jobs)
                .await?;
            total_jobs += count;
            results.push(JenkinsSyncServerResult {
                server_id: server.id,
                server_name: server.name,
                jobs: count,
                fetched_at,
            });
        }
        Ok(JenkinsSyncResult {
            servers: results,
            total_jobs,
        })
    }

    pub async fn list_jenkins_jobs(
        &self,
        environment: Option<&str>,
        service: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<JenkinsJob>, AppError> {
        let env_filter = environment
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let service_filter = service
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let search_filter = search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let jobs = self.jenkins_store.list_jenkins_jobs(None).await?;
        Ok(jobs
            .into_iter()
            .filter(|job| {
                env_filter
                    .as_ref()
                    .is_none_or(|env| job.environment.eq_ignore_ascii_case(env))
            })
            .filter(|job| {
                service_filter
                    .as_ref()
                    .is_none_or(|svc| job.service.eq_ignore_ascii_case(svc))
            })
            .filter(|job| {
                search_filter.as_ref().is_none_or(|needle| {
                    job.name.to_ascii_lowercase().contains(needle)
                        || job.full_name.to_ascii_lowercase().contains(needle)
                })
            })
            .collect())
    }

    async fn find_jenkins_job(&self, reference: &str) -> Result<JenkinsJob, AppError> {
        let reference = reference.trim();
        let jobs = self.jenkins_store.list_jenkins_jobs(None).await?;
        let job = jobs
            .into_iter()
            .find(|job| {
                job.id.eq_ignore_ascii_case(reference)
                    || job.name.eq_ignore_ascii_case(reference)
                    || job.full_name.eq_ignore_ascii_case(reference)
            })
            .ok_or_else(|| {
                if reference.is_empty() {
                    AppError::InvalidInput("jenkins job name is required".into())
                } else {
                    AppError::NotFound(format!(
                        "jenkins job '{reference}' (run `jenkins sync` first)"
                    ))
                }
            })?;
        Ok(job)
    }

    pub async fn jenkins_builds(
        &self,
        job_ref: &str,
        limit: Option<u32>,
    ) -> Result<Vec<JenkinsBuildInfo>, AppError> {
        let job = self.find_jenkins_job(job_ref).await?;
        let server = self.resolve_jenkins_server(&job.server_id).await?;
        let conn = self.jenkins_conn(&server).await?;
        let limit = limit.unwrap_or(10).clamp(1, 50);
        Ok(self.jenkins_api.list_builds(&conn, &job.url, limit).await?)
    }

    pub async fn jenkins_last_success(
        &self,
        job_ref: &str,
    ) -> Result<JenkinsLastSuccess, AppError> {
        let job = self.find_jenkins_job(job_ref).await?;
        let server = self.resolve_jenkins_server(&job.server_id).await?;
        let number = job.last_success_number.ok_or_else(|| {
            AppError::InvalidInput(format!(
                "jenkins job '{}' has no successful build",
                job.name
            ))
        })?;
        let conn = self.jenkins_conn(&server).await?;
        let build = self.jenkins_api.get_build(&conn, &job.url, number).await?;
        let commit_sha = build.commit_sha.clone().ok_or_else(|| {
            AppError::InvalidInput(format!(
                "jenkins build {}#{} has no git commit revision in its record; cannot map it to source code",
                job.name, number
            ))
        })?;
        Ok(JenkinsLastSuccess {
            server_id: server.id,
            server_name: server.name,
            job,
            build,
            commit_sha,
        })
    }

    /// Find the Jenkins job for `(service, environment)` and resolve its last
    /// successful build commit.
    pub async fn resolve_last_success(
        &self,
        service: &str,
        environment: &str,
    ) -> Result<JenkinsLastSuccess, AppError> {
        let jobs = self
            .list_jenkins_jobs(Some(environment), Some(service), None)
            .await?;
        let job = jobs.into_iter().next().ok_or_else(|| {
            AppError::NotFound(format!(
                "no jenkins job for service '{service}' environment '{environment}'; run `jenkins sync` and check the job name pattern <service>-<env>"
            ))
        })?;
        self.jenkins_last_success(&job.id).await
    }

    /// Snapshot used by `context` / manifest hints.
    pub fn jenkins_policy_hint() -> serde_json::Value {
        json!({
            "read_only": ["jenkins server list", "jenkins jobs", "jenkins builds", "jenkins last-success"],
            "manual": ["jenkins server add", "jenkins server remove"],
            "reserved": ["jenkins trigger (requires human approval via operation policy)"]
        })
    }
}

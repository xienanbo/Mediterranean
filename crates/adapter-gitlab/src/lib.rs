//! GitLab REST API adapter (v4).
//!
//! Uses a personal/group access token via the `PRIVATE-TOKEN` header. Projects
//! are listed across all pages with `membership=true` so group/subgroup
//! projects accessible to the token are included.

use std::time::Duration;

use async_trait::async_trait;
use ports::{GitLabApi, GitLabConn, GitLabProjectInfo, PortError};
use reqwest::Client;
use serde_json::Value;

const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 200;

pub struct HttpGitLab {
    timeout: Duration,
}

impl Default for HttpGitLab {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpGitLab {
    pub fn new() -> Self {
        Self {
            timeout: Duration::from_secs(30),
        }
    }

    fn client(&self, conn: &GitLabConn) -> Result<Client, PortError> {
        Client::builder()
            .timeout(self.timeout)
            .danger_accept_invalid_certs(!conn.verify_tls)
            .build()
            .map_err(|e| PortError::GitLab(format!("build http client: {e}")))
    }

    fn api_url(base: &str, path: &str) -> String {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    async fn send_json(
        &self,
        client: &Client,
        conn: &GitLabConn,
        url: &str,
        query: &[(&str, String)],
    ) -> Result<Value, PortError> {
        let response = client
            .get(url)
            .header("PRIVATE-TOKEN", &conn.token)
            .header("Accept", "application/json")
            .query(query)
            .send()
            .await
            .map_err(|e| PortError::GitLab(format!("request {url} failed: {e}")))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| PortError::GitLab(format!("read {url} response: {e}")))?;
        if !status.is_success() {
            let snippet: String = body.chars().take(300).collect();
            return Err(PortError::GitLab(format!(
                "GitLab returned HTTP {} for {url}: {}",
                status.as_u16(),
                snippet.trim()
            )));
        }
        serde_json::from_str(&body)
            .map_err(|e| PortError::GitLab(format!("invalid GitLab JSON from {url}: {e}")))
    }

    /// Upgrade the GitLab-provided clone URL to match the scheme the user
    /// configured for the account (https). GitLab generates `http_url_to_repo`
    /// from its own external_url, which may be `http://` even when the user
    /// entered `https://`; cloning over `http://` gets redirected to https and
    /// the redirect drops the Authorization header.
    fn normalize_repo_scheme(repo_url: &str, base_url: &str) -> String {
        if base_url.to_ascii_lowercase().starts_with("https://") {
            if let Some(rest) = repo_url.strip_prefix("http://") {
                return format!("https://{rest}");
            }
            if let Some(rest) = repo_url.strip_prefix("HTTP://") {
                return format!("https://{rest}");
            }
        }
        repo_url.to_string()
    }

    fn parse_project(value: &Value) -> Option<GitLabProjectInfo> {
        let id = value.get("id")?.as_u64()?;
        let path_with_namespace = value
            .get("path_with_namespace")
            .and_then(Value::as_str)?
            .trim()
            .to_string();
        if path_with_namespace.is_empty() {
            return None;
        }
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&path_with_namespace)
            .to_string();
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or_else(|| path_with_namespace.rsplit('/').next().unwrap_or(&path_with_namespace))
            .to_string();
        let http_url_to_repo = value
            .get("http_url_to_repo")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if http_url_to_repo.is_empty() {
            return None;
        }
        let default_branch = value
            .get("default_branch")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Some(GitLabProjectInfo {
            id,
            name,
            path,
            path_with_namespace,
            http_url_to_repo,
            default_branch,
        })
    }
}

#[async_trait]
impl GitLabApi for HttpGitLab {
    async fn test_connection(&self, conn: &GitLabConn) -> Result<String, PortError> {
        let client = self.client(conn)?;
        let url = Self::api_url(&conn.url, "api/v4/user");
        let value = self.send_json(&client, conn, &url, &[]).await?;
        let username = value
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let name = value.get("name").and_then(Value::as_str).unwrap_or_default();
        if username.is_empty() {
            Ok("GitLab 连接正常".to_string())
        } else if name.is_empty() || name == username {
            Ok(format!("GitLab 用户 {username}"))
        } else {
            Ok(format!("GitLab 用户 {name}（{username}）"))
        }
    }

    async fn list_projects(&self, conn: &GitLabConn) -> Result<Vec<GitLabProjectInfo>, PortError> {
        let client = self.client(conn)?;
        let url = Self::api_url(&conn.url, "api/v4/projects");
        let mut projects = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for page in 1..=MAX_PAGES {
            let page_text = page.to_string();
            let query = [
                ("membership", "true".to_string()),
                ("per_page", PER_PAGE.to_string()),
                ("page", page_text),
                ("order_by", "path".to_string()),
                ("sort", "asc".to_string()),
            ];
            let value = self.send_json(&client, conn, &url, &query).await?;
            let Some(items) = value.as_array() else {
                return Err(PortError::GitLab(format!(
                    "unexpected GitLab projects response from {url}"
                )));
            };
            for item in items {
                if let Some(mut project) = Self::parse_project(item) {
                    project.http_url_to_repo =
                        Self::normalize_repo_scheme(&project.http_url_to_repo, &conn.url);
                    if seen.insert(project.id) {
                        projects.push(project);
                    }
                }
            }
            if items.len() < PER_PAGE {
                break;
            }
        }
        Ok(projects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_repo_scheme_upgrades_http_when_account_is_https() {
        assert_eq!(
            HttpGitLab::normalize_repo_scheme(
                "http://git.example.com/group/proj.git",
                "https://git.example.com"
            ),
            "https://git.example.com/group/proj.git"
        );
        // Already https stays untouched.
        assert_eq!(
            HttpGitLab::normalize_repo_scheme(
                "https://git.example.com/group/proj.git",
                "https://git.example.com"
            ),
            "https://git.example.com/group/proj.git"
        );
        // Account configured as http keeps the http clone URL.
        assert_eq!(
            HttpGitLab::normalize_repo_scheme(
                "http://git.example.com/group/proj.git",
                "http://git.example.com"
            ),
            "http://git.example.com/group/proj.git"
        );
    }
}

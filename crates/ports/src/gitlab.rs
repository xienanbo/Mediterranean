use async_trait::async_trait;
use domain::GitLabAccount;
use serde::{Deserialize, Serialize};

use crate::PortError;

#[derive(Debug, Clone)]
pub struct GitLabConn {
    pub url: String,
    pub token: String,
    pub verify_tls: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLabProjectInfo {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub path_with_namespace: String,
    pub http_url_to_repo: String,
    pub default_branch: Option<String>,
}

#[async_trait]
pub trait GitLabApi: Send + Sync {
    /// Validate credentials; returns a short description of the account.
    async fn test_connection(&self, conn: &GitLabConn) -> Result<String, PortError>;
    /// List every project visible to the account (all pages).
    async fn list_projects(&self, conn: &GitLabConn) -> Result<Vec<GitLabProjectInfo>, PortError>;
}

#[async_trait]
pub trait GitLabStore: Send + Sync {
    async fn save_gitlab_account(&self, account: &GitLabAccount) -> Result<(), PortError>;
    async fn list_gitlab_accounts(&self) -> Result<Vec<GitLabAccount>, PortError>;
    async fn get_gitlab_account(&self, reference: &str) -> Result<Option<GitLabAccount>, PortError>;
    async fn remove_gitlab_account(
        &self,
        reference: &str,
    ) -> Result<Option<GitLabAccount>, PortError>;
}

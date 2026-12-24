use std::path::Path;

use async_trait::async_trait;
use domain::GitRepo;
use serde::{Deserialize, Serialize};

use crate::PortError;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitStatus {
    /// Current branch name, or `None` when HEAD is detached / unborn.
    pub branch: Option<String>,
    pub head: Option<String>,
    pub subject: Option<String>,
    pub detached: bool,
    /// Tracked files with uncommitted changes (staged or unstaged).
    pub dirty: bool,
    /// Untracked files are present.
    pub untracked: bool,
    /// Short `git status --porcelain` lines (capped).
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitSyncResult {
    pub fetch_output: String,
    pub branch: Option<String>,
    pub head_before: Option<String>,
    pub head_after: Option<String>,
    pub fast_forwarded: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitSwitchOutcome {
    pub previous_head: Option<String>,
    pub new_head: String,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitCommit {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    pub timestamp_ms: i64,
    pub subject: String,
}

#[async_trait]
pub trait GitOps: Send + Sync {
    async fn validate_repo(&self, path: &Path) -> Result<(), PortError>;
    async fn status(&self, path: &Path) -> Result<GitStatus, PortError>;
    /// `git fetch --prune <remote>` only; never moves HEAD.
    async fn fetch(&self, path: &Path, remote: &str) -> Result<String, PortError>;
    /// Fetch, then fast-forward the current branch when it is clean and has
    /// an upstream. Detached HEAD or a dirty tree only fetches.
    async fn sync(&self, path: &Path, remote: &str) -> Result<GitSyncResult, PortError>;
    async fn resolve_commit(&self, path: &Path, rev: &str) -> Result<String, PortError>;
    async fn switch_detach(
        &self,
        path: &Path,
        commit: &str,
        discard: bool,
    ) -> Result<GitSwitchOutcome, PortError>;
    async fn log(&self, path: &Path, limit: u32) -> Result<Vec<GitCommit>, PortError>;
}

#[async_trait]
pub trait GitRepoStore: Send + Sync {
    async fn save_git_repo(&self, repo: &GitRepo) -> Result<(), PortError>;
    async fn list_git_repos(&self) -> Result<Vec<GitRepo>, PortError>;
    async fn get_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError>;
    async fn remove_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError>;
    async fn update_git_fetch_state(
        &self,
        id: &str,
        fetched_at: i64,
        ok: bool,
        error: Option<&str>,
    ) -> Result<(), PortError>;
}

use std::path::Path;

use async_trait::async_trait;
use domain::{GitEnvProfile, GitRepo, RepoEnvBranch};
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

/// Temporary HTTP authentication for clone/fetch. It is only passed to the
/// git process (never stored in `.git/config`).
#[derive(Debug, Clone, Default)]
pub struct GitHttpAuth {
    /// Value for `http.extraHeader`, e.g. `Authorization: Basic ...`.
    pub header: String,
    /// Verify TLS certificates (false only for self-signed GitLab).
    pub verify_tls: bool,
    /// Optional `(from, to)` URL prefix rewrite applied via
    /// `url.<to>.insteadOf=<from>`. Used to transparently upgrade `http://`
    /// remotes to `https://` so the Authorization header survives (git drops
    /// custom auth headers when following an http -> https redirect).
    pub url_rewrite: Option<(String, String)>,
}

#[async_trait]
pub trait GitOps: Send + Sync {
    async fn validate_repo(&self, path: &Path) -> Result<(), PortError>;
    /// Clone a remote repository into `path`.
    async fn clone_repo(
        &self,
        url: &str,
        path: &Path,
        auth: Option<&GitHttpAuth>,
    ) -> Result<(), PortError>;
    async fn status(&self, path: &Path) -> Result<GitStatus, PortError>;
    /// `git fetch --prune <remote>` only; never moves HEAD.
    async fn fetch(
        &self,
        path: &Path,
        remote: &str,
        auth: Option<&GitHttpAuth>,
    ) -> Result<String, PortError>;
    /// Fetch, then fast-forward the current branch when it is clean and has
    /// an upstream. Detached HEAD or a dirty tree only fetches.
    async fn sync(
        &self,
        path: &Path,
        remote: &str,
        auth: Option<&GitHttpAuth>,
    ) -> Result<GitSyncResult, PortError>;
    /// First configured remote name (usually `origin`), if any.
    async fn default_remote(&self, path: &Path) -> Result<Option<String>, PortError>;
    /// URL configured for the given remote (e.g. `origin`), if any.
    async fn remote_url(&self, path: &Path, remote: &str) -> Result<Option<String>, PortError>;
    /// Switch to a local branch aligned with `origin/<branch>` (checkout +
    /// fast-forward). Refuses a dirty tree unless `discard` is true.
    async fn switch_to_branch(
        &self,
        path: &Path,
        branch: &str,
        discard: bool,
    ) -> Result<GitSwitchOutcome, PortError>;
    async fn resolve_commit(&self, path: &Path, rev: &str) -> Result<String, PortError>;
    async fn switch_detach(
        &self,
        path: &Path,
        commit: &str,
        discard: bool,
    ) -> Result<GitSwitchOutcome, PortError>;
    async fn log(&self, path: &Path, limit: u32) -> Result<Vec<GitCommit>, PortError>;
    /// Total number of commits reachable from any ref (used for hot ordering).
    async fn commit_count(&self, path: &Path) -> Result<u64, PortError>;
}

#[async_trait]
pub trait GitRepoStore: Send + Sync {
    async fn save_git_repo(&self, repo: &GitRepo) -> Result<(), PortError>;
    async fn list_git_repos(&self) -> Result<Vec<GitRepo>, PortError>;
    async fn get_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError>;
    async fn remove_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError>;
    async fn remove_git_repos_by_account(&self, account_id: &str) -> Result<usize, PortError>;
    async fn update_git_fetch_state(
        &self,
        id: &str,
        fetched_at: i64,
        ok: bool,
        error: Option<&str>,
    ) -> Result<(), PortError>;

    async fn list_git_envs(&self) -> Result<Vec<GitEnvProfile>, PortError>;
    async fn save_git_env(&self, env: &GitEnvProfile) -> Result<(), PortError>;
    async fn remove_git_env(&self, reference: &str) -> Result<Option<GitEnvProfile>, PortError>;
    async fn list_repo_env_branches(
        &self,
        env_id: Option<&str>,
    ) -> Result<Vec<RepoEnvBranch>, PortError>;
    async fn set_repo_env_branch(
        &self,
        repo_id: &str,
        env_id: &str,
        branch: Option<&str>,
        updated_at: i64,
    ) -> Result<(), PortError>;
}

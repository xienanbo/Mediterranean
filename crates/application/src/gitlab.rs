//! GitLab account use cases: account config, credential test, and syncing all
//! accessible projects into a local directory (cloning missing repositories and
//! adopting existing local git work trees).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use domain::{GitLabAccount, GitRepo};
use ports::{GitHttpAuth, GitLabConn};
use serde::Serialize;
use uuid::Uuid;

use crate::{App, AppError};

pub struct NewGitLabAccount {
    pub name: String,
    pub url: String,
    pub token: String,
    pub local_dir: String,
    pub verify_tls: bool,
}

pub struct UpdateGitLabAccount {
    pub name: String,
    pub url: String,
    pub token: Option<String>,
    pub local_dir: String,
    pub verify_tls: bool,
}

pub struct TestGitLabAccountInput {
    pub existing_id: Option<String>,
    pub url: String,
    pub token: Option<String>,
    pub verify_tls: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitLabProjectFailure {
    pub project: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitLabSyncResult {
    pub account_id: String,
    pub account_name: String,
    pub local_dir: String,
    pub total_projects: usize,
    pub cloned: Vec<String>,
    pub adopted: Vec<String>,
    pub failed: Vec<GitLabProjectFailure>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitLabSyncProgress {
    pub account_id: String,
    pub account_name: String,
    /// `listing` | `syncing` | `scanning` | `done`
    pub phase: String,
    pub total: usize,
    pub processed: usize,
    pub current: Option<String>,
    pub cloned: usize,
    pub adopted: usize,
    pub failed: usize,
    pub message: String,
}

pub type GitLabProgressCallback = Arc<dyn Fn(GitLabSyncProgress) + Send + Sync>;

#[allow(clippy::too_many_arguments)]
fn emit_gitlab_progress(
    on_progress: Option<&GitLabProgressCallback>,
    account: &GitLabAccount,
    phase: &str,
    total: usize,
    processed: usize,
    current: Option<String>,
    cloned: usize,
    adopted: usize,
    failed: usize,
    message: String,
) {
    let Some(callback) = on_progress else {
        return;
    };
    callback(GitLabSyncProgress {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        phase: phase.to_string(),
        total,
        processed,
        current,
        cloned,
        adopted,
        failed,
        message,
    });
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn gitlab_token_ref(id: &str) -> String {
    format!("gitlab:{id}:token")
}

pub(crate) fn gitlab_auth_header(token: &str) -> String {
    // GitLab accepts HTTP Basic auth with username `oauth2` and a PAT/OAuth
    // token for git HTTP operations.
    let encoded = STANDARD.encode(format!("oauth2:{token}"));
    format!("Authorization: Basic {encoded}")
}

/// Compute an `http://host/` -> `https://host/` rewrite for an account whose
/// configured URL is https. GitLab's API may return `http://` clone URLs (its
/// own external_url setting), and git drops the Authorization header when an
/// http request is redirected to https; rewriting the URL up front keeps the
/// token effective without changing the user's repo remotes.
fn https_rewrite_for(base_url: &str) -> Option<(String, String)> {
    let base = base_url.trim().trim_end_matches('/');
    let rest = base.strip_prefix("https://")?;
    let host = rest.split('/').next().unwrap_or("").trim();
    if host.is_empty() {
        return None;
    }
    Some((format!("http://{host}/"), format!("https://{host}/")))
}

fn gitlab_http_auth(account: &GitLabAccount, token: &str) -> GitHttpAuth {
    GitHttpAuth {
        header: gitlab_auth_header(token),
        verify_tls: account.verify_tls,
        url_rewrite: https_rewrite_for(&account.url),
    }
}

fn normalize_url(url: &str) -> Result<String, AppError> {
    let trimmed = url.trim().trim_end_matches('/').to_string();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(AppError::InvalidInput(format!(
            "gitlab url must start with http:// or https://, got '{url}'"
        )));
    }
    Ok(trimmed)
}

fn canonical_text(path: &Path) -> Result<String, AppError> {
    let canonical = std::fs::canonicalize(path)
        .map_err(|e| AppError::InvalidInput(format!("path '{}': {e}", path.display())))?;
    let text = canonical.to_string_lossy().into_owned();
    Ok(text
        .strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text))
}

fn normalize_local_dir(input: &str) -> Result<String, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("local directory is required".into()));
    }
    let raw = PathBuf::from(trimmed);
    let absolute = if raw.is_absolute() {
        raw
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::Internal(format!("current dir: {e}")))?
            .join(raw)
    };
    if absolute.exists() && !absolute.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "local directory is not a directory: {}",
            absolute.display()
        )));
    }
    std::fs::create_dir_all(&absolute)
        .map_err(|e| AppError::InvalidInput(format!("create {}: {e}", absolute.display())))?;
    canonical_text(&absolute)
}

fn path_key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// Local directory layout for a synced GitLab project: flatten all projects
/// directly under `local_dir/<project.path>` (ignoring groups) so existing
/// flat clones are adopted instead of cloned a second time under
/// `local_dir/<group>/<project>`. When two visible projects share the same
/// project path, fall back to the nested `path_with_namespace` layout for the
/// colliding projects to avoid overwriting each other.
fn synced_target_segments(
    project_path: &str,
    path_with_namespace: &str,
    flat_name_duplicated: bool,
) -> Vec<String> {
    let flat = project_path.trim().trim_matches('/');
    if !flat_name_duplicated && !flat.is_empty() && !flat.contains('/') {
        vec![flat.to_string()]
    } else {
        path_with_namespace
            .trim()
            .trim_matches('/')
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect()
    }
}

fn dir_is_empty(path: &Path) -> bool {
    std::fs::read_dir(path)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(false)
}

fn unique_repo_name(repos: &[GitRepo], short: &str, fallback: &str) -> String {
    let short = short.trim();
    let fallback = fallback.trim().trim_matches('/');
    let base = if !short.is_empty() { short } else { fallback };
    let base = if base.is_empty() { "repo" } else { base };
    let is_taken = |name: &str| repos.iter().any(|repo| repo.name.eq_ignore_ascii_case(name));
    if !is_taken(base) {
        return base.to_string();
    }
    if !fallback.is_empty() && !fallback.eq_ignore_ascii_case(base) && !is_taken(fallback) {
        return fallback.to_string();
    }
    for index in 2..=9999 {
        let candidate = format!("{base}-{index}");
        if !is_taken(&candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", Uuid::new_v4())
}

fn scan_git_repo_dirs(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        if dir.join(".git").exists() {
            out.push(dir.to_path_buf());
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name == ".git" || name == "node_modules" {
                continue;
            }
            walk(&entry.path(), out);
        }
    }

    let mut out = Vec::new();
    if root.is_dir() {
        walk(root, &mut out);
    }
    out.sort();
    out
}

impl App {
    async fn gitlab_token(&self, account_id: &str) -> Result<String, AppError> {
        self.vault
            .get(&gitlab_token_ref(account_id))
            .await?
            .ok_or_else(|| {
                AppError::Vault(format!(
                    "missing gitlab token for account '{account_id}'; edit account to set it again"
                ))
            })
    }

    fn gitlab_conn(&self, account: &GitLabAccount, token: String) -> GitLabConn {
        GitLabConn {
            url: account.url.clone(),
            token,
            verify_tls: account.verify_tls,
        }
    }

    pub(crate) async fn gitlab_git_auth(
        &self,
        account_id: Option<&str>,
    ) -> Option<GitHttpAuth> {
        let id = account_id?;
        let account = self.gitlab_store.get_gitlab_account(id).await.ok().flatten()?;
        let token = self.vault.get(&gitlab_token_ref(id)).await.ok().flatten()?;
        Some(gitlab_http_auth(&account, &token))
    }

    pub async fn add_gitlab_account(
        &self,
        input: NewGitLabAccount,
    ) -> Result<GitLabAccount, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("gitlab account name is required".into()));
        }
        let url = normalize_url(&input.url)?;
        let token = input.token.trim().to_string();
        if token.is_empty() {
            return Err(AppError::InvalidInput("gitlab access token is required".into()));
        }
        let local_dir = normalize_local_dir(&input.local_dir)?;
        let existing = self.gitlab_store.list_gitlab_accounts().await?;
        if existing
            .iter()
            .any(|account| account.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "gitlab account '{name}' already exists"
            )));
        }
        if existing
            .iter()
            .any(|account| path_key(&account.local_dir) == path_key(&local_dir))
        {
            return Err(AppError::InvalidInput(format!(
                "local directory '{}' is already used by another gitlab account",
                local_dir
            )));
        }
        // Verify the token and server reachability before persisting anything.
        let conn = GitLabConn {
            url: url.clone(),
            token: token.clone(),
            verify_tls: input.verify_tls,
        };
        self.gitlab_api.test_connection(&conn).await?;
        let account = GitLabAccount {
            id: Uuid::new_v4().to_string(),
            name,
            url,
            local_dir,
            verify_tls: input.verify_tls,
            created_at: now_ms(),
        };
        self.vault
            .set(&gitlab_token_ref(&account.id), &token)
            .await?;
        self.gitlab_store.save_gitlab_account(&account).await?;
        Ok(account)
    }

    pub async fn update_gitlab_account(
        &self,
        reference: &str,
        input: UpdateGitLabAccount,
    ) -> Result<GitLabAccount, AppError> {
        let existing = self.resolve_gitlab_account(reference).await?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("gitlab account name is required".into()));
        }
        let url = normalize_url(&input.url)?;
        let local_dir = normalize_local_dir(&input.local_dir)?;
        let accounts = self.gitlab_store.list_gitlab_accounts().await?;
        if accounts
            .iter()
            .any(|account| account.id != existing.id && account.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "gitlab account '{name}' already exists"
            )));
        }
        if accounts.iter().any(|account| {
            account.id != existing.id && path_key(&account.local_dir) == path_key(&local_dir)
        }) {
            return Err(AppError::InvalidInput(format!(
                "local directory '{}' is already used by another gitlab account",
                local_dir
            )));
        }
        let new_token = input
            .token
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let effective_token = match new_token.clone() {
            Some(token) => token,
            None => self.gitlab_token(&existing.id).await?,
        };
        // Verify the (possibly new) token and server before persisting changes.
        let conn = GitLabConn {
            url: url.clone(),
            token: effective_token,
            verify_tls: input.verify_tls,
        };
        self.gitlab_api.test_connection(&conn).await?;
        if let Some(token) = new_token {
            self.vault
                .set(&gitlab_token_ref(&existing.id), &token)
                .await?;
        }
        let updated = GitLabAccount {
            id: existing.id,
            name,
            url,
            local_dir,
            verify_tls: input.verify_tls,
            created_at: existing.created_at,
        };
        self.gitlab_store.save_gitlab_account(&updated).await?;
        Ok(updated)
    }

    pub async fn list_gitlab_accounts(&self) -> Result<Vec<GitLabAccount>, AppError> {
        Ok(self.gitlab_store.list_gitlab_accounts().await?)
    }

    pub async fn resolve_gitlab_account(
        &self,
        reference: &str,
    ) -> Result<GitLabAccount, AppError> {
        self.gitlab_store
            .get_gitlab_account(reference)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("gitlab account '{reference}'")))
    }

    pub async fn remove_gitlab_account(&self, reference: &str) -> Result<GitLabAccount, AppError> {
        let account = self.resolve_gitlab_account(reference).await?;
        self.gitlab_store.remove_gitlab_account(&account.id).await?;
        let _ = self
            .git_store
            .remove_git_repos_by_account(&account.id)
            .await;
        let _ = self.vault.delete(&gitlab_token_ref(&account.id)).await;
        Ok(account)
    }

    pub async fn test_gitlab_account(&self, reference: &str) -> Result<String, AppError> {
        let account = self.resolve_gitlab_account(reference).await?;
        let token = self.gitlab_token(&account.id).await?;
        let conn = self.gitlab_conn(&account, token);
        Ok(self.gitlab_api.test_connection(&conn).await?)
    }

    pub async fn test_gitlab_account_draft(
        &self,
        input: TestGitLabAccountInput,
    ) -> Result<String, AppError> {
        let url = normalize_url(&input.url)?;
        let token = match input
            .token
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            Some(token) => token,
            None => match input.existing_id.as_deref() {
                Some(id) => self.gitlab_token(id).await?,
                None => {
                    return Err(AppError::InvalidInput(
                        "gitlab access token is required".into(),
                    ))
                }
            },
        };
        let conn = GitLabConn {
            url,
            token,
            verify_tls: input.verify_tls,
        };
        Ok(self.gitlab_api.test_connection(&conn).await?)
    }

    async fn register_gitlab_repo(
        &self,
        path: &Path,
        account_id: &str,
        short_name: &str,
        fallback_name: &str,
        repos: &mut Vec<GitRepo>,
    ) -> Result<GitRepo, AppError> {
        let path_text = canonical_text(path)?;
        let service = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| short_name.to_string());
        let remote = self
            .git_ops
            .default_remote(path)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "origin".to_string());
        let name = unique_repo_name(repos, short_name, fallback_name);
        let repo = GitRepo {
            id: Uuid::new_v4().to_string(),
            name,
            path: path_text,
            service,
            remote,
            account_id: Some(account_id.to_string()),
            created_at: now_ms(),
            last_fetch_at: None,
            last_fetch_ok: None,
            last_fetch_error: None,
        };
        self.git_store.save_git_repo(&repo).await?;
        repos.push(repo.clone());
        Ok(repo)
    }

    async fn link_repo_account(
        &self,
        repo: &mut GitRepo,
        account_id: &str,
    ) -> Result<(), AppError> {
        if repo.account_id.as_deref() == Some(account_id) {
            return Ok(());
        }
        repo.account_id = Some(account_id.to_string());
        self.git_store.save_git_repo(repo).await?;
        Ok(())
    }

    /// List every project accessible to the GitLab account, clone missing
    /// projects flat under `local_dir/<project.path>` (nested fallback only on
    /// name collisions), and adopt any existing local git work trees found
    /// under `local_dir`.
    pub async fn sync_gitlab_account(
        &self,
        reference: &str,
        on_progress: Option<GitLabProgressCallback>,
    ) -> Result<GitLabSyncResult, AppError> {
        let account = self.resolve_gitlab_account(reference).await?;
        let token = self.gitlab_token(&account.id).await?;
        let conn = self.gitlab_conn(&account, token.clone());
        let mut cloned = Vec::new();
        let mut adopted = Vec::new();
        let mut failed = Vec::new();
        emit_gitlab_progress(
            on_progress.as_ref(),
            &account,
            "listing",
            0,
            0,
            None,
            0,
            0,
            0,
            "正在验证 GitLab 连接…".to_string(),
        );
        // Fail fast on a bad token / unreachable server before touching the
        // local directory or cloning anything.
        self.gitlab_api.test_connection(&conn).await?;
        emit_gitlab_progress(
            on_progress.as_ref(),
            &account,
            "listing",
            0,
            0,
            None,
            0,
            0,
            0,
            "正在读取 GitLab 项目列表…".to_string(),
        );
        let projects = self.gitlab_api.list_projects(&conn).await?;
        let total_projects = projects.len();
        let auth = gitlab_http_auth(&account, &token);
        let local_dir = PathBuf::from(&account.local_dir);
        let mut repos = self.git_store.list_git_repos().await?;
        let mut handled_projects = BTreeSet::new();
        let mut flat_name_counts: HashMap<String, usize> = HashMap::new();
        for project in &projects {
            *flat_name_counts
                .entry(project.path.trim().to_ascii_lowercase())
                .or_default() += 1;
        }
        emit_gitlab_progress(
            on_progress.as_ref(),
            &account,
            "syncing",
            total_projects,
            0,
            None,
            cloned.len(),
            adopted.len(),
            failed.len(),
            format!("共 {total_projects} 个项目，开始同步…"),
        );

        for (index, project) in projects.into_iter().enumerate() {
            let rel = project.path_with_namespace.trim_matches('/').to_string();
            let segments: Vec<&str> = rel.split('/').collect();
            if rel.is_empty()
                || segments
                    .iter()
                    .any(|part| part.is_empty() || *part == "." || *part == "..")
            {
                failed.push(GitLabProjectFailure {
                    project: rel.clone(),
                    error: "invalid project path".to_string(),
                });
                emit_gitlab_progress(
                    on_progress.as_ref(),
                    &account,
                    "syncing",
                    total_projects,
                    index + 1,
                    Some(rel.clone()),
                    cloned.len(),
                    adopted.len(),
                    failed.len(),
                    format!("已跳过：{rel}"),
                );
                continue;
            }
            if !handled_projects.insert(rel.to_lowercase()) {
                continue;
            }
            emit_gitlab_progress(
                on_progress.as_ref(),
                &account,
                "syncing",
                total_projects,
                index,
                Some(rel.clone()),
                cloned.len(),
                adopted.len(),
                failed.len(),
                format!("正在处理：{rel}"),
            );
            let flat_name_duplicated = flat_name_counts
                .get(&project.path.trim().to_ascii_lowercase())
                .copied()
                .unwrap_or(0)
                > 1;
            let target_segments =
                synced_target_segments(&project.path, &rel, flat_name_duplicated);
            let mut target = local_dir.clone();
            for segment in &target_segments {
                target.push(segment);
            }
            let target_exists = target.exists();
            let target_is_repo = if target_exists {
                self.git_ops.validate_repo(&target).await.is_ok()
            } else {
                false
            };
            if target_is_repo {
                let target_text = canonical_text(&target)?;
                let key = path_key(&target_text);
                if let Some(pos) = repos.iter().position(|repo| path_key(&repo.path) == key) {
                    self.link_repo_account(&mut repos[pos], &account.id)
                        .await?;
                } else {
                    self.register_gitlab_repo(
                        &target,
                        &account.id,
                        &project.name,
                        &rel,
                        &mut repos,
                    )
                    .await?;
                    adopted.push(rel.clone());
                }
                emit_gitlab_progress(
                    on_progress.as_ref(),
                    &account,
                    "syncing",
                    total_projects,
                    index + 1,
                    Some(rel.clone()),
                    cloned.len(),
                    adopted.len(),
                    failed.len(),
                    format!("已纳入已有项目：{rel}"),
                );
                continue;
            }
            if target_exists && !dir_is_empty(&target) {
                failed.push(GitLabProjectFailure {
                    project: rel.clone(),
                    error: format!(
                        "local path already exists and is not a git repository: {}",
                        target.display()
                    ),
                });
                emit_gitlab_progress(
                    on_progress.as_ref(),
                    &account,
                    "syncing",
                    total_projects,
                    index + 1,
                    Some(rel.clone()),
                    cloned.len(),
                    adopted.len(),
                    failed.len(),
                    format!("处理失败：{rel}"),
                );
                continue;
            }
            if let Some(parent) = target.parent() {
                if let Err(err) = std::fs::create_dir_all(parent) {
                    failed.push(GitLabProjectFailure {
                        project: rel.clone(),
                        error: format!("create {}: {err}", parent.display()),
                    });
                    emit_gitlab_progress(
                        on_progress.as_ref(),
                        &account,
                        "syncing",
                        total_projects,
                        index + 1,
                        Some(rel.clone()),
                        cloned.len(),
                        adopted.len(),
                        failed.len(),
                        format!("处理失败：{rel}"),
                    );
                    continue;
                }
            }
            match self
                .git_ops
                .clone_repo(&project.http_url_to_repo, &target, Some(&auth))
                .await
            {
                Ok(()) => {
                    let target_text = canonical_text(&target)?;
                    let key = path_key(&target_text);
                    if let Some(pos) =
                        repos.iter().position(|repo| path_key(&repo.path) == key)
                    {
                        self.link_repo_account(&mut repos[pos], &account.id)
                            .await?;
                    } else {
                        self.register_gitlab_repo(
                            &target,
                            &account.id,
                            &project.name,
                            &rel,
                            &mut repos,
                        )
                        .await?;
                    }
                    cloned.push(rel.clone());
                    emit_gitlab_progress(
                        on_progress.as_ref(),
                        &account,
                        "syncing",
                        total_projects,
                        index + 1,
                        Some(rel.clone()),
                        cloned.len(),
                        adopted.len(),
                        failed.len(),
                        format!("已克隆：{rel}"),
                    );
                }
                Err(err) => {
                    failed.push(GitLabProjectFailure {
                        project: rel.clone(),
                        error: err.to_string(),
                    });
                    emit_gitlab_progress(
                        on_progress.as_ref(),
                        &account,
                        "syncing",
                        total_projects,
                        index + 1,
                        Some(rel.clone()),
                        cloned.len(),
                        adopted.len(),
                        failed.len(),
                        format!("克隆失败：{rel}"),
                    );
                }
            }
        }

        // Adopt any git work trees already present in the selected directory.
        emit_gitlab_progress(
            on_progress.as_ref(),
            &account,
            "scanning",
            total_projects,
            total_projects,
            None,
            cloned.len(),
            adopted.len(),
            failed.len(),
            "正在扫描本地目录中已有的 Git 项目…".to_string(),
        );
        for path in scan_git_repo_dirs(&local_dir) {
            let Ok(path_text) = canonical_text(&path) else {
                continue;
            };
            let key = path_key(&path_text);
            if let Some(pos) = repos.iter().position(|repo| path_key(&repo.path) == key) {
                if repos[pos].account_id.is_none() {
                    self.link_repo_account(&mut repos[pos], &account.id)
                        .await?;
                }
                continue;
            }
            let rel = path
                .strip_prefix(&local_dir)
                .ok()
                .map(|suffix| {
                    suffix
                        .components()
                        .map(|component| component.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            let short = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            let fallback = if rel.is_empty() { short.clone() } else { rel.clone() };
            emit_gitlab_progress(
                on_progress.as_ref(),
                &account,
                "scanning",
                total_projects,
                total_projects,
                Some(fallback.clone()),
                cloned.len(),
                adopted.len(),
                failed.len(),
                format!("正在纳入本地项目：{fallback}"),
            );
            match self
                .register_gitlab_repo(&path, &account.id, &short, &fallback, &mut repos)
                .await
            {
                Ok(repo) => {
                    let label = if rel.is_empty() { repo.name } else { rel };
                    adopted.push(label);
                }
                Err(err) => failed.push(GitLabProjectFailure {
                    project: fallback,
                    error: err.to_string(),
                }),
            }
        }

        let result = GitLabSyncResult {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            local_dir: account.local_dir.clone(),
            total_projects,
            cloned,
            adopted,
            failed,
        };
        emit_gitlab_progress(
            on_progress.as_ref(),
            &account,
            "done",
            total_projects,
            total_projects,
            None,
            result.cloned.len(),
            result.adopted.len(),
            result.failed.len(),
            format!(
                "同步完成：新克隆 {}，纳入已有 {}，失败 {}",
                result.cloned.len(),
                result.adopted.len(),
                result.failed.len()
            ),
        );
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_rewrite_for_builds_instead_of_pair() {
        assert_eq!(
            https_rewrite_for("https://git.example.com/"),
            Some((
                "http://git.example.com/".to_string(),
                "https://git.example.com/".to_string()
            ))
        );
        assert_eq!(
            https_rewrite_for("https://git.example.com:8443"),
            Some((
                "http://git.example.com:8443/".to_string(),
                "https://git.example.com:8443/".to_string()
            ))
        );
        // Plain http accounts must not be rewritten to https.
        assert_eq!(https_rewrite_for("http://git.example.com"), None);
        assert_eq!(https_rewrite_for("https://"), None);
    }
}


#[cfg(test)]
mod layout_tests {
    use super::synced_target_segments;

    #[test]
    fn flat_layout_uses_project_segment() {
        assert_eq!(
            synced_target_segments("xchd_sys_server", "erp/xchd_sys_server", false),
            vec!["xchd_sys_server".to_string()]
        );
    }

    #[test]
    fn duplicated_flat_names_fall_back_to_nested_layout() {
        assert_eq!(
            synced_target_segments("common", "group_a/common", true),
            vec!["group_a".to_string(), "common".to_string()]
        );
    }
}

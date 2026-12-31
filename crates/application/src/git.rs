//! Local Git repository use cases: registration, scheduled fetch,
//! status/log, and switching the working tree to a release commit.
//!
//! Switching is a high-risk operation: it goes through the operation policy
//! gate (`authorize_operation`, kind `git`) and the shared human approval
//! broker before touching the working tree.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use domain::GitRepo;
use ports::{GitCommit, GitStatus, GitSyncResult};
use serde::Serialize;
use uuid::Uuid;

use crate::operation::OperationOptions;
use crate::{App, AppError};

pub struct NewGitRepo {
    pub name: String,
    pub path: String,
    pub service: Option<String>,
    pub remote: Option<String>,
}

pub struct UpdateGitRepo {
    pub name: String,
    pub path: String,
    pub service: Option<String>,
    pub remote: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitRepoWithStatus {
    #[serde(flatten)]
    pub repo: GitRepo,
    pub status: Option<GitStatus>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoCommitCount {
    pub repo_id: String,
    pub commits: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitFetchReport {
    pub repo_id: String,
    pub repo_name: String,
    pub path: String,
    pub ok: bool,
    pub fetched_at: i64,
    pub fetch_output: String,
    pub note: String,
    pub head_before: Option<String>,
    pub head_after: Option<String>,
    pub fast_forwarded: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GitSwitchRequest {
    /// Explicit commit/ref to check out.
    pub rev: Option<String>,
    /// Environment name; resolved via the Jenkins job `<service>-<env>` last
    /// successful build.
    pub env: Option<String>,
    /// Discard tracked uncommitted changes before switching (still requires
    /// explicit human approval; `--discard` triggers its own policy rule).
    pub discard: bool,
    /// Resolve and report the target without checking anything out.
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitSwitchResult {
    pub repo_id: String,
    pub repo_name: String,
    pub path: String,
    pub previous_head: Option<String>,
    pub new_head: String,
    pub branch: Option<String>,
    pub subject: Option<String>,
    pub detached: bool,
    /// `rev` or `jenkins`
    pub source: String,
    pub job_name: Option<String>,
    pub build_number: Option<u32>,
    pub dry_run: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn normalize_repo_path(input: &str) -> Result<PathBuf, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("repo path is required".into()));
    }
    let raw = PathBuf::from(trimmed);
    let absolute = if raw.is_absolute() {
        raw
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::Internal(format!("current dir: {e}")))?
            .join(raw)
    };
    let canonical = std::fs::canonicalize(&absolute)
        .map_err(|e| AppError::InvalidInput(format!("repo path '{}': {e}", absolute.display())))?;
    let text = canonical.to_string_lossy();
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        Ok(PathBuf::from(stripped))
    } else {
        Ok(canonical)
    }
}

fn short(sha: Option<&str>) -> String {
    sha.map(|s| s.chars().take(10).collect()).unwrap_or_default()
}

impl App {
    pub async fn add_git_repo(&self, input: NewGitRepo) -> Result<GitRepo, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("repo name is required".into()));
        }
        let path = normalize_repo_path(&input.path)?;
        self.git_ops
            .validate_repo(&path)
            .await
            .map_err(|e| AppError::Git(e.to_string()))?;
        if name.eq_ignore_ascii_case(".") || name.contains(['/', '\\', ' ']) {
            return Err(AppError::InvalidInput(format!(
                "invalid repo name '{name}'"
            )));
        }
        let existing = self.git_store.list_git_repos().await?;
        if existing
            .iter()
            .any(|repo| repo.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "git repo '{name}' already exists"
            )));
        }
        let path_text = path.to_string_lossy().into_owned();
        if existing.iter().any(|repo| repo.path.eq_ignore_ascii_case(&path_text)) {
            return Err(AppError::InvalidInput(format!(
                "path '{}' is already registered as repo '{}'",
                path_text,
                existing
                    .iter()
                    .find(|repo| repo.path.eq_ignore_ascii_case(&path_text))
                    .map(|r| r.name.as_str())
                    .unwrap_or_default()
            )));
        }
        let service = input
            .service
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| name.clone());
        let remote = input
            .remote
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "origin".to_string());
        let repo = GitRepo {
            id: Uuid::new_v4().to_string(),
            name,
            path: path_text,
            service,
            remote,
            account_id: None,
            created_at: now_ms(),
            last_fetch_at: None,
            last_fetch_ok: None,
            last_fetch_error: None,
        };
        self.git_store.save_git_repo(&repo).await?;
        Ok(repo)
    }

    pub async fn update_git_repo(
        &self,
        reference: &str,
        input: UpdateGitRepo,
    ) -> Result<GitRepo, AppError> {
        let existing = self.resolve_git_repo(reference).await?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput("repo name is required".into()));
        }
        if name.eq_ignore_ascii_case(".") || name.contains(['/', '\\', ' ']) {
            return Err(AppError::InvalidInput(format!(
                "invalid repo name '{name}'"
            )));
        }
        let path = normalize_repo_path(&input.path)?;
        self.git_ops
            .validate_repo(&path)
            .await
            .map_err(|e| AppError::Git(e.to_string()))?;
        let existing_repos = self.git_store.list_git_repos().await?;
        if existing_repos
            .iter()
            .any(|repo| repo.id != existing.id && repo.name.eq_ignore_ascii_case(&name))
        {
            return Err(AppError::InvalidInput(format!(
                "git repo '{name}' already exists"
            )));
        }
        let path_text = path.to_string_lossy().into_owned();
        if let Some(other) = existing_repos.iter().find(|repo| {
            repo.id != existing.id && repo.path.eq_ignore_ascii_case(&path_text)
        }) {
            return Err(AppError::InvalidInput(format!(
                "path '{}' is already registered as repo '{}'",
                path_text, other.name
            )));
        }
        let service = input
            .service
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| name.clone());
        let remote = input
            .remote
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "origin".to_string());
        let updated = GitRepo {
            id: existing.id,
            name,
            path: path_text,
            service,
            remote,
            account_id: existing.account_id,
            created_at: existing.created_at,
            last_fetch_at: existing.last_fetch_at,
            last_fetch_ok: existing.last_fetch_ok,
            last_fetch_error: existing.last_fetch_error,
        };
        self.git_store.save_git_repo(&updated).await?;
        Ok(updated)
    }

    pub async fn list_git_repos(&self) -> Result<Vec<GitRepo>, AppError> {
        Ok(self.git_store.list_git_repos().await?)
    }

    pub async fn resolve_git_repo(&self, reference: &str) -> Result<GitRepo, AppError> {
        self.git_store
            .get_git_repo(reference)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("git repo '{reference}'")))
    }

    pub async fn remove_git_repo(&self, reference: &str) -> Result<GitRepo, AppError> {
        self.git_store
            .remove_git_repo(reference)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("git repo '{reference}'")))
    }

    pub async fn list_git_repos_with_status(&self) -> Result<Vec<GitRepoWithStatus>, AppError> {
        let repos = self.git_store.list_git_repos().await?;
        let mut set = tokio::task::JoinSet::new();
        for repo in repos {
            let git_ops = self.git_ops.clone();
            set.spawn(async move {
                let path = PathBuf::from(&repo.path);
                match git_ops.status(&path).await {
                    Ok(status) => GitRepoWithStatus {
                        repo,
                        status: Some(status),
                        error: None,
                    },
                    Err(err) => GitRepoWithStatus {
                        repo,
                        status: None,
                        error: Some(err.to_string()),
                    },
                }
            });
        }
        let mut out = Vec::new();
        while let Some(result) = set.join_next().await {
            if let Ok(item) = result {
                out.push(item);
            }
        }
        Ok(out)
    }

    /// Commit counts per repository, computed concurrently. Used by the UI to
    /// sort repositories by activity ("hot first") without blocking the list.
    pub async fn list_git_repo_commit_counts(
        &self,
    ) -> Result<Vec<RepoCommitCount>, AppError> {
        let repos = self.git_store.list_git_repos().await?;
        let mut set = tokio::task::JoinSet::new();
        for repo in repos {
            let git_ops = self.git_ops.clone();
            set.spawn(async move {
                let commits = git_ops
                    .commit_count(Path::new(&repo.path))
                    .await
                    .unwrap_or(0);
                RepoCommitCount {
                    repo_id: repo.id,
                    commits,
                }
            });
        }
        let mut out = Vec::new();
        while let Some(result) = set.join_next().await {
            if let Ok(item) = result {
                out.push(item);
            }
        }
        Ok(out)
    }

    pub async fn git_repo_status(&self, reference: &str) -> Result<GitRepoWithStatus, AppError> {
        let repo = self.resolve_git_repo(reference).await?;
        let path = Path::new(&repo.path);
        match self.git_ops.status(path).await {
            Ok(status) => Ok(GitRepoWithStatus {
                repo,
                status: Some(status),
                error: None,
            }),
            Err(err) => Ok(GitRepoWithStatus {
                repo,
                status: None,
                error: Some(err.to_string()),
            }),
        }
    }

    pub async fn git_repo_log(
        &self,
        reference: &str,
        limit: Option<u32>,
    ) -> Result<Vec<GitCommit>, AppError> {
        let repo = self.resolve_git_repo(reference).await?;
        let limit = limit.unwrap_or(10).clamp(1, 100);
        self.git_ops
            .log(Path::new(&repo.path), limit)
            .await
            .map_err(Into::into)
    }

    /// Fetch one or all repositories.
    ///
    /// When `fast_forward` is true (background timer), each clean branch with
    /// an upstream is also fast-forwarded; detached HEAD and dirty trees are
    /// only fetched. Failures are collected per repository and never abort
    /// the whole batch.
    pub async fn fetch_git_repos(
        &self,
        repo_ref: Option<&str>,
        fast_forward: bool,
        opts: &OperationOptions,
    ) -> Result<Vec<GitFetchReport>, AppError> {
        let repos = match repo_ref {
            Some(reference) => vec![self.resolve_git_repo(reference).await?],
            None => self.git_store.list_git_repos().await?,
        };
        let mut reports = Vec::new();
        for repo in repos {
            let path = Path::new(&repo.path);
            let command_text = format!(
                "git {} --repo {} --remote {}",
                if fast_forward { "sync" } else { "fetch" },
                repo.name,
                repo.remote
            );
            let fetched_at = now_ms();
            let auth = self.gitlab_git_auth(repo.account_id.as_deref()).await;
            let outcome: Result<(String, GitSyncResult), AppError> = if fast_forward {
                match self.git_ops.sync(path, &repo.remote, auth.as_ref()).await {
                    Ok(result) => Ok((result.fetch_output.clone(), result)),
                    Err(err) => Err(err.into()),
                }
            } else {
                match self.git_ops.fetch(path, &repo.remote, auth.as_ref()).await {
                    Ok(output) => Ok((
                        output.clone(),
                        GitSyncResult {
                            fetch_output: output,
                            ..Default::default()
                        },
                    )),
                    Err(err) => Err(err.into()),
                }
            };
            match outcome {
                Ok((fetch_output, sync)) => {
                    self.git_store
                        .update_git_fetch_state(&repo.id, fetched_at, true, None)
                        .await?;
                    let note = if sync.note.is_empty() {
                        "fetched".to_string()
                    } else {
                        sync.note.clone()
                    };
                    self.record_activity(
                        &opts.actor,
                        "git_fetch",
                        &repo.name,
                        Some(&command_text),
                        true,
                        None,
                        &note,
                    )
                    .await;
                    let head_after = if fast_forward {
                        sync.head_after.clone()
                    } else {
                        self.git_ops.status(path).await.ok().and_then(|s| s.head)
                    };
                    reports.push(GitFetchReport {
                        repo_id: repo.id.clone(),
                        repo_name: repo.name.clone(),
                        path: repo.path.clone(),
                        ok: true,
                        fetched_at,
                        fetch_output,
                        note,
                        head_before: sync.head_before,
                        head_after,
                        fast_forwarded: sync.fast_forwarded,
                        error: None,
                    });
                }
                Err(err) => {
                    let message = err.to_string();
                    self.git_store
                        .update_git_fetch_state(&repo.id, fetched_at, false, Some(&message))
                        .await?;
                    self.record_activity(
                        &opts.actor,
                        "git_fetch_failed",
                        &repo.name,
                        Some(&command_text),
                        false,
                        None,
                        &message,
                    )
                    .await;
                    reports.push(GitFetchReport {
                        repo_id: repo.id.clone(),
                        repo_name: repo.name.clone(),
                        path: repo.path.clone(),
                        ok: false,
                        fetched_at,
                        fetch_output: String::new(),
                        note: String::new(),
                        head_before: None,
                        head_after: None,
                        fast_forwarded: false,
                        error: Some(message),
                    });
                }
            }
        }
        Ok(reports)
    }

    /// Background timer entry point used by the desktop app.
    pub async fn background_sync_git(&self) -> Vec<GitFetchReport> {
        self.fetch_git_repos(None, true, &OperationOptions::background())
            .await
            .unwrap_or_default()
    }

    /// Switch a repository to a specific commit or to the last successful
    /// Jenkins release of an environment.
    pub async fn switch_git_repo(
        &self,
        reference: &str,
        request: GitSwitchRequest,
        opts: &OperationOptions,
    ) -> Result<GitSwitchResult, AppError> {
        let repo = self.resolve_git_repo(reference).await?;
        let path = Path::new(&repo.path);
        let status = self.git_ops.status(path).await?;

        let rev = request
            .rev
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let env = request
            .env
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if rev.is_none() == env.is_none() {
            return Err(AppError::InvalidInput(
                "specify exactly one of --rev <sha|ref> or --env <environment>".into(),
            ));
        }

        let (commit_sha, source, job_name, build_number) = if let Some(rev) = rev.clone() {
            let sha = self
                .git_ops
                .resolve_commit(path, &rev)
                .await
                .map_err(|e| AppError::Git(e.to_string()))?;
            (sha, "rev".to_string(), None, None)
        } else {
            let env = env.clone().unwrap_or_default();
            let last = self.resolve_last_success(&repo.service, &env).await?;
            (
                last.commit_sha.clone(),
                "jenkins".to_string(),
                Some(last.job.name.clone()),
                Some(last.build.number),
            )
        };

        // Canonical operation text: always bound to the resolved commit, so
        // an approval for `--env prod` stays valid only for the commit that
        // was current when the request was evaluated.
        let mut canonical = format!("git switch --repo {} --rev {}", repo.name, commit_sha);
        if request.discard {
            canonical.push_str(" --discard");
        }

        if request.dry_run {
            return Ok(GitSwitchResult {
                repo_id: repo.id,
                repo_name: repo.name,
                path: repo.path,
                previous_head: status.head,
                new_head: commit_sha,
                branch: status.branch,
                subject: None,
                detached: true,
                source,
                job_name,
                build_number,
                dry_run: true,
            });
        }

        self.authorize_operation("git", &repo.name, &canonical, opts)
            .await?;

        let outcome = match self
            .git_ops
            .switch_detach(path, &commit_sha, request.discard)
            .await
        {
            Ok(outcome) => outcome,
            Err(err) => {
                self.record_activity(
                    &opts.actor,
                    "git_switch_failed",
                    &repo.name,
                    Some(&canonical),
                    false,
                    None,
                    &err.to_string(),
                )
                .await;
                return Err(AppError::Git(err.to_string()));
            }
        };
        let after = self.git_ops.status(path).await.ok();
        let summary = format!(
            "{} -> {}{}",
            short(outcome.previous_head.as_deref()),
            short(Some(&outcome.new_head)),
            match (&job_name, build_number) {
                (Some(job), Some(build)) => format!(" (jenkins {job} #{build})"),
                _ => String::new(),
            }
        );
        self.record_activity(
            &opts.actor,
            "git_switch",
            &repo.name,
            Some(&canonical),
            true,
            None,
            &summary,
        )
        .await;
        Ok(GitSwitchResult {
            repo_id: repo.id,
            repo_name: repo.name,
            path: repo.path,
            previous_head: outcome.previous_head,
            new_head: outcome.new_head,
            branch: outcome.branch,
            subject: after.and_then(|s| s.subject),
            detached: true,
            source,
            job_name,
            build_number,
            dry_run: false,
        })
    }
}

//! Environment-based batch switching of local Git repositories.
//!
//! The resolver evaluates an ordered list of strategies and returns, for each
//! strategy, the full chain of steps it executed plus per-repository targets
//! (branch / commit) and the exact step where information is missing. The
//! apply step switches selected repositories using the chosen strategy, either
//! to the environment branch (latest) or to a specific deployed commit.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use domain::{GitEnvProfile, GitRepo, JenkinsJob, RepoEnvBranch};
use ports::{GitStatus, JenkinsBuildInfo, JenkinsConn, JenkinsJobConfigInfo};
use serde::Serialize;
use uuid::Uuid;

use crate::operation::OperationOptions;
use crate::{App, AppError};

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvStep {
    pub key: String,
    pub title: String,
    /// `ok` | `failed` | `skipped`
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvTarget {
    pub repo_id: String,
    pub repo_name: String,
    pub repo_path: String,
    pub service: String,
    pub status: String, // `resolved` | `missing`
    pub branch: Option<String>,
    pub commit_sha: Option<String>,
    pub detail: String,
    pub reason: Option<String>,
    pub current_branch: Option<String>,
    pub current_head: Option<String>,
    pub dirty: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvStrategyPlan {
    pub id: String,
    pub title: String,
    pub priority: u32,
    /// `recommended` | `available` | `unavailable`
    pub status: String,
    pub unavailable_reason: Option<String>,
    pub steps: Vec<GitEnvStep>,
    pub targets: Vec<GitEnvTarget>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvPlan {
    pub env: GitEnvProfile,
    pub mode: String,
    pub strategies: Vec<GitEnvStrategyPlan>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvApplyItem {
    pub repo_id: String,
    pub repo_name: String,
    pub path: String,
    pub ok: bool,
    pub dry_run: bool,
    pub previous_head: Option<String>,
    pub new_head: Option<String>,
    pub branch: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitEnvApplyResult {
    pub env_id: String,
    pub env_name: String,
    pub mode: String,
    pub strategy_id: String,
    pub dry_run: bool,
    pub discard: bool,
    pub items: Vec<GitEnvApplyItem>,
}

struct RepoState {
    status: Option<GitStatus>,
    remote_url: Option<String>,
}

#[derive(Clone)]
struct EffectiveBuild {
    job: JenkinsJob,
    build: JenkinsBuildInfo,
    commit_sha: Option<String>,
    branch: Option<String>,
    deploy: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn short(sha: Option<&str>) -> String {
    sha.map(|s| s.chars().take(10).collect()).unwrap_or_default()
}

fn param_ci<'a>(params: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn param_commit(params: &BTreeMap<String, String>) -> Option<String> {
    let mut fallback = None;
    for (name, value) in params {
        let lower = name.to_ascii_lowercase();
        let looks_rev = lower.contains("commit")
            || lower.contains("sha")
            || lower.contains("revision")
            || lower.contains("git_commit");
        let text = value.trim();
        let is_hash =
            (7..=40).contains(&text.len()) && text.chars().all(|c| c.is_ascii_hexdigit());
        if !looks_rev || !is_hash {
            continue;
        }
        if text.len() == 40 {
            return Some(text.to_string());
        }
        fallback.get_or_insert_with(|| text.to_string());
    }
    fallback
}

fn strip_ref(branch: &str) -> String {
    let mut b = branch.trim();
    for prefix in [
        "refs/remotes/origin/",
        "refs/remotes/",
        "refs/heads/",
        "origin/",
    ] {
        if let Some(rest) = b.strip_prefix(prefix) {
            b = rest;
            break;
        }
    }
    b.to_string()
}

fn normalize_git_path(url: &str) -> Option<String> {
    let s = url.trim();
    if s.is_empty() {
        return None;
    }
    if !s.contains("://") {
        if let Some(idx) = s.find(':') {
            return clean_git_path(&s[idx + 1..]);
        }
        return None;
    }
    let rest = s.split_once("://").map(|(_, r)| r)?;
    let (_host, path) = rest.split_once('/')?;
    clean_git_path(path)
}

fn clean_git_path(path: &str) -> Option<String> {
    let p = path.trim().trim_matches('/');
    let p = p.strip_suffix(".git").unwrap_or(p).trim_matches('/');
    if p.is_empty() {
        None
    } else {
        Some(p.to_ascii_lowercase())
    }
}

fn alnum_lower(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Score how well a local repository matches a Jenkins SCM path. Higher is
/// better; `None` means no match. Exact matches win, then separator-
/// insensitive equality, then containment (e.g. repo `xchd_web` vs SCM path
/// `xc_client/xchd_web_v2`), with a minimum token length to avoid noisy hits.
fn repo_match_score(repo: &GitRepo, state: Option<&RepoState>, scm_path: &str) -> Option<u8> {
    let scm_path = scm_path.trim().trim_matches('/').to_ascii_lowercase();
    if let Some(url) = state.and_then(|s| s.remote_url.as_deref()) {
        if let Some(remote_path) = normalize_git_path(url) {
            if remote_path == scm_path {
                return Some(4);
            }
        }
    }
    let last = scm_path.rsplit('/').next().unwrap_or(&scm_path);
    let last_alnum = alnum_lower(last);
    let repo_tokens: Vec<String> = [repo.service.trim(), repo.name.trim()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .map(alnum_lower)
        .filter(|t| !t.is_empty())
        .collect();
    if repo_tokens.iter().any(|t| {
        let service_eq = repo.service.trim().eq_ignore_ascii_case(last);
        let name_eq = repo.name.trim().eq_ignore_ascii_case(last);
        service_eq || name_eq || *t == last_alnum
    }) {
        return Some(3);
    }
    let scm_alnum = alnum_lower(&scm_path);
    let contained = repo_tokens.iter().any(|token| {
        if token.len() < 4 {
            return false;
        }
        scm_alnum.contains(token.as_str())
            || scm_path
                .split('/')
                .filter(|seg| seg.len() >= 4)
                .any(|seg| token.contains(&alnum_lower(seg)))
    }) || (last_alnum.len() >= 4
        && repo_tokens.iter().any(|token| token.contains(&last_alnum)));
    if contained {
        Some(2)
    } else {
        None
    }
}

fn repo_matches_scm_path(repo: &GitRepo, state: Option<&RepoState>, scm_path: &str) -> bool {
    repo_match_score(repo, state, scm_path).is_some()
}

/// Jenkins environment suffixes a profile maps to. Supports comma/slash/
/// semicolon separated aliases, e.g. `hw-prod,prod` for one logical "生产".
fn env_jenkins_targets(env: &GitEnvProfile) -> Vec<String> {
    let raw = if env.jenkins_env.trim().is_empty() {
        env.name.trim()
    } else {
        env.jenkins_env.trim()
    };
    let mut out: Vec<String> = raw
        .split(|c| matches!(c, ',' | ';' | '/' | ' ' | '|'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    out.sort_by_key(|s| s.to_ascii_lowercase());
    out.dedup_by_key(|s| s.to_ascii_lowercase());
    out
}

fn env_jenkins_name(env: &GitEnvProfile) -> String {
    env_jenkins_targets(env).join(",")
}

fn base_target(repo: &GitRepo, state: Option<&RepoState>) -> GitEnvTarget {
    GitEnvTarget {
        repo_id: repo.id.clone(),
        repo_name: repo.name.clone(),
        repo_path: repo.path.clone(),
        service: repo.service.clone(),
        status: "missing".to_string(),
        branch: None,
        commit_sha: None,
        detail: String::new(),
        reason: None,
        current_branch: state
            .and_then(|s| s.status.as_ref())
            .and_then(|s| s.branch.clone()),
        current_head: state
            .and_then(|s| s.status.as_ref())
            .and_then(|s| s.head.clone()),
        dirty: state
            .and_then(|s| s.status.as_ref())
            .map(|s| s.dirty || s.untracked)
            .unwrap_or(false),
    }
}

async fn effective_success_build(
    app: &App,
    conn: &JenkinsConn,
    job: &JenkinsJob,
    build: &JenkinsBuildInfo,
) -> Option<EffectiveBuild> {
    if build.building || build.result.as_deref() != Some("SUCCESS") {
        return None;
    }
    let deploy = param_ci(&build.parameters, "Deploy")
        .unwrap_or("")
        .to_string();
    if deploy.eq_ignore_ascii_case("restart") {
        return None;
    }
    let mut target = build.clone();
    let mut deploy_note = deploy.clone();
    if deploy.eq_ignore_ascii_case("rollback") {
        if let Some(rv) = param_ci(&build.parameters, "Rollback_Version")
            .and_then(|v| v.trim().parse::<u32>().ok())
        {
            if let Ok(fetched) = app.jenkins_api.get_build(conn, &job.url, rv).await {
                target = fetched;
            }
            deploy_note = format!("rollback#{rv}");
        }
    }
    let branch = param_ci(&target.parameters, "BranchName")
        .or_else(|| param_ci(&target.parameters, "branch"))
        .map(strip_ref)
        .or_else(|| target.branch.as_deref().map(strip_ref))
        .filter(|b| !b.is_empty());
    let commit_sha = target
        .commit_sha
        .clone()
        .or_else(|| param_commit(&target.parameters));
    Some(EffectiveBuild {
        job: job.clone(),
        build: target,
        commit_sha,
        branch,
        deploy: deploy_note,
    })
}

fn strategy_status(
    id: &str,
    title: &str,
    priority: u32,
    steps: Vec<GitEnvStep>,
    targets: Vec<GitEnvTarget>,
) -> GitEnvStrategyPlan {
    let resolved = targets.iter().filter(|t| t.status == "resolved").count();
    let unavailable_reason = if resolved > 0 {
        None
    } else {
        steps
            .iter()
            .find(|s| s.status == "failed")
            .map(|s| format!("{}：{}", s.title, s.detail))
            .or_else(|| Some("没有解析到任何仓库的目标版本".to_string()))
    };
    GitEnvStrategyPlan {
        id: id.to_string(),
        title: title.to_string(),
        priority,
        status: if resolved > 0 {
            "available".to_string()
        } else {
            "unavailable".to_string()
        },
        unavailable_reason,
        steps,
        targets,
    }
}


fn append_skipped(steps: &mut Vec<GitEnvStep>, chain: &[(&str, &str)], failed_key: &str) {
    if let Some(pos) = chain.iter().position(|(k, _)| *k == failed_key) {
        for (k, t) in chain.iter().skip(pos + 1) {
            steps.push(step(k, t, "skipped", "前置步骤未完成"));
        }
    }
}

fn step(key: &str, title: &str, status: &str, detail: impl Into<String>) -> GitEnvStep {
    GitEnvStep {
        key: key.to_string(),
        title: title.to_string(),
        status: status.to_string(),
        detail: detail.into(),
    }
}

impl App {
    /// List configured environments. On first use, seed profiles from the
    /// environments discovered in synced Jenkins jobs.
    pub async fn list_git_envs(&self) -> Result<Vec<GitEnvProfile>, AppError> {
        let mut envs = self.git_store.list_git_envs().await?;
        if envs.is_empty() {
            let jobs = self.jenkins_store.list_jenkins_jobs(None).await?;
            let mut names: BTreeSet<String> = BTreeSet::new();
            for job in jobs {
                let env = job.environment.trim().to_string();
                if !env.is_empty() {
                    names.insert(env);
                }
            }
            for name in names {
                let profile = GitEnvProfile {
                    id: Uuid::new_v4().to_string(),
                    name: name.clone(),
                    domain: String::new(),
                    jenkins_env: name,
                    created_at: now_ms(),
                };
                let _ = self.git_store.save_git_env(&profile).await;
            }
            envs = self.git_store.list_git_envs().await?;
        }
        Ok(envs)
    }

    async fn resolve_git_env_profile(&self, reference: &str) -> Result<GitEnvProfile, AppError> {
        let envs = self.list_git_envs().await?;
        envs.into_iter()
            .find(|e| {
                e.id.eq_ignore_ascii_case(reference)
                    || e.name.eq_ignore_ascii_case(reference)
                    || (!e.jenkins_env.is_empty() && e.jenkins_env.eq_ignore_ascii_case(reference))
            })
            .ok_or_else(|| AppError::NotFound(format!("git environment '{reference}'")))
    }

    pub async fn save_git_env(
        &self,
        id: Option<String>,
        name: String,
        domain: String,
        jenkins_env: String,
    ) -> Result<GitEnvProfile, AppError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "environment name is required".into(),
            ));
        }
        let domain = domain
            .trim()
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .to_string();
        let jenkins_env = jenkins_env.trim().to_string();
        let existing = self.git_store.list_git_envs().await?;
        if existing.iter().any(|e| {
            e.name.eq_ignore_ascii_case(&name) && id.as_deref() != Some(e.id.as_str())
        }) {
            return Err(AppError::InvalidInput(format!(
                "git environment '{name}' already exists"
            )));
        }
        let profile = match id.as_deref().filter(|v| !v.trim().is_empty()) {
            Some(existing_id) => {
                let found = existing
                    .iter()
                    .find(|e| e.id == existing_id)
                    .ok_or_else(|| {
                        AppError::NotFound(format!("git environment '{existing_id}'"))
                    })?;
                GitEnvProfile {
                    id: found.id.clone(),
                    name,
                    domain,
                    jenkins_env,
                    created_at: found.created_at,
                }
            }
            None => GitEnvProfile {
                id: Uuid::new_v4().to_string(),
                name,
                domain,
                jenkins_env,
                created_at: now_ms(),
            },
        };
        self.git_store.save_git_env(&profile).await?;
        Ok(profile)
    }

    pub async fn remove_git_env(&self, reference: &str) -> Result<(), AppError> {
        let removed = self.git_store.remove_git_env(reference).await?;
        if removed.is_none() {
            return Err(AppError::NotFound(format!(
                "git environment '{reference}'"
            )));
        }
        Ok(())
    }

    pub async fn list_repo_env_branches(
        &self,
        env_ref: &str,
    ) -> Result<Vec<RepoEnvBranch>, AppError> {
        let env = self.resolve_git_env_profile(env_ref).await?;
        Ok(self.git_store.list_repo_env_branches(Some(&env.id)).await?)
    }

    pub async fn set_repo_env_branch(
        &self,
        repo_ref: &str,
        env_ref: &str,
        branch: Option<String>,
    ) -> Result<(), AppError> {
        let env = self.resolve_git_env_profile(env_ref).await?;
        let repo = self.resolve_git_repo(repo_ref).await?;
        let branch = branch.filter(|b| !b.trim().is_empty());
        self.git_store
            .set_repo_env_branch(&repo.id, &env.id, branch.as_deref(), now_ms())
            .await?;
        Ok(())
    }

    async fn repo_states(&self, repos: &[GitRepo]) -> HashMap<String, RepoState> {
        let mut states = HashMap::new();
        for repo in repos {
            let path = PathBuf::from(&repo.path);
            let status = self.git_ops.status(&path).await.ok();
            let remote_url = self
                .git_ops
                .remote_url(&path, &repo.remote)
                .await
                .ok()
                .flatten();
            states.insert(repo.id.clone(), RepoState { status, remote_url });
        }
        states
    }

    async fn jenkins_conns(&self) -> HashMap<String, JenkinsConn> {
        let mut conns = HashMap::new();
        let Ok(servers) = self.jenkins_store.list_jenkins_servers().await else {
            return conns;
        };
        for server in servers {
            if let Ok(conn) = self.jenkins_conn(&server).await {
                conns.insert(server.id.clone(), conn);
            }
        }
        conns
    }

    /// Evaluate all strategies for an environment. `mode` is `branch` (follow
    /// the environment branch's latest commit) or `commit` (exact deployed
    /// commit, detached HEAD).
    pub async fn resolve_git_env_plan(
        &self,
        env_ref: &str,
        mode: &str,
    ) -> Result<GitEnvPlan, AppError> {
        let mode = match mode.trim().to_ascii_lowercase().as_str() {
            "branch" => "branch",
            "commit" => "commit",
            other => {
                return Err(AppError::InvalidInput(format!(
                    "invalid switch mode '{other}', expected 'branch' or 'commit'"
                )))
            }
        };
        let env = self.resolve_git_env_profile(env_ref).await?;
        let repos = self.git_store.list_git_repos().await?;
        let states = self.repo_states(&repos).await;
        let jobs = self.jenkins_store.list_jenkins_jobs(None).await?;
        let conns = self.jenkins_conns().await;

        let deploy_chain = self
            .strategy_deploy_chain(&env, mode, &repos, &states, &jobs, &conns)
            .await;
        let jenkins_direct = self
            .strategy_jenkins_direct(&env, mode, &repos, &states, &jobs, &conns)
            .await;
        let manual = self.strategy_manual(&env, mode, &repos, &states).await?;
        let mut strategies = vec![deploy_chain, jenkins_direct, manual];
        let mut recommended = false;
        for strategy in &mut strategies {
            if strategy.status == "available" && !recommended {
                strategy.status = "recommended".to_string();
                recommended = true;
            }
        }
        Ok(GitEnvPlan {
            env,
            mode: mode.to_string(),
            strategies,
        })
    }

    fn env_jobs<'a>(env: &GitEnvProfile, jobs: &'a [JenkinsJob]) -> Vec<&'a JenkinsJob> {
        let targets = env_jenkins_targets(env);
        let filtered: Vec<&JenkinsJob> = jobs
            .iter()
            .filter(|j| {
                targets
                    .iter()
                    .any(|t| j.environment.eq_ignore_ascii_case(t))
            })
            .collect();
        if filtered.is_empty() && env.jenkins_env.trim().is_empty() {
            jobs.iter().collect()
        } else {
            filtered
        }
    }

    async fn scm_urls_for_jobs(
        &self,
        jobs: &[&JenkinsJob],
        conns: &HashMap<String, JenkinsConn>,
    ) -> Vec<(JenkinsJob, Option<String>, Option<String>)> {
        let mut out = Vec::new();
        for job in jobs {
            let Some(conn) = conns.get(&job.server_id) else {
                out.push(((*job).clone(), None, Some("Jenkins 服务器未配置凭据".into())));
                continue;
            };
            match self.jenkins_api.get_job_config_info(conn, &job.url).await {
                Ok(info) => out.push(((*job).clone(), info.scm_url, None)),
                Err(err) => out.push(((*job).clone(), None, Some(err.to_string()))),
            }
        }
        out
    }

    async fn job_effective_builds(
        &self,
        conn: &JenkinsConn,
        job: &JenkinsJob,
    ) -> Result<Vec<EffectiveBuild>, String> {
        let builds = self
            .jenkins_api
            .list_builds(conn, &job.url, 15)
            .await
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for build in builds.iter() {
            if let Some(effective) = effective_success_build(self, conn, job, build).await {
                out.push(effective);
            }
        }
        Ok(out)
    }

    async fn strategy_jenkins_direct(
        &self,
        env: &GitEnvProfile,
        mode: &str,
        repos: &[GitRepo],
        states: &HashMap<String, RepoState>,
        jobs: &[JenkinsJob],
        conns: &HashMap<String, JenkinsConn>,
    ) -> GitEnvStrategyPlan {
        let mut steps: Vec<GitEnvStep> = Vec::new();
        let mut targets: Vec<GitEnvTarget> = repos
            .iter()
            .map(|repo| base_target(repo, states.get(&repo.id)))
            .collect();
        let env_jobs = Self::env_jobs(env, jobs);
        let env_name = env_jenkins_name(env);
        if env_jobs.is_empty() {
            steps.push(step(
                "env_jobs",
                "选择 Jenkins 环境任务",
                "failed",
                format!(
                    "Jenkins 中没有 environment={env_name} 的任务（已同步 {} 个任务），请先同步 Jenkins 或检查环境配置",
                    jobs.len()
                ),
            ));
            append_skipped(
                &mut steps,
                &[("env_jobs", "选择 Jenkins 环境任务"), ("job_scm", "读取任务 Git 仓库配置"), ("versions", "解析各仓库目标版本")],
                "env_jobs",
            );
            for t in &mut targets {
                t.reason = Some(format!("没有 environment={env_name} 的 Jenkins 任务"));
            }
            return strategy_status(
                "jenkins_direct",
                "Jenkins 构建记录（直连）",
                2,
                steps,
                targets,
            );
        }
        steps.push(step(
            "env_jobs",
            "选择 Jenkins 环境任务",
            "ok",
            format!(
                "environment={env_name} 的任务 {} 个：{}",
                env_jobs.len(),
                env_jobs
                    .iter()
                    .map(|j| j.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));

        let scm = self.scm_urls_for_jobs(&env_jobs, conns).await;
        let with_url: Vec<(JenkinsJob, String)> = scm
            .iter()
            .filter_map(|(job, url, _)| url.clone().map(|u| (job.clone(), u)))
            .collect();
        let scm_errors = scm.iter().filter(|(_, url, _)| url.is_none()).count();
        if with_url.is_empty() {
            steps.push(step(
                "job_scm",
                "读取任务 Git 仓库配置",
                "failed",
                format!("无法从任务 config.xml 解析到 Git 仓库地址（{scm_errors} 个任务失败）"),
            ));
            append_skipped(
                &mut steps,
                &[("env_jobs", "选择 Jenkins 环境任务"), ("job_scm", "读取任务 Git 仓库配置"), ("versions", "解析各仓库目标版本")],
                "job_scm",
            );
            for t in &mut targets {
                t.reason = Some("Jenkins 任务没有可用的 Git SCM 配置".into());
            }
            return strategy_status(
                "jenkins_direct",
                "Jenkins 构建记录（直连）",
                2,
                steps,
                targets,
            );
        }
        steps.push(step(
            "job_scm",
            "读取任务 Git 仓库配置",
            "ok",
            format!(
                "{} 个任务解析到 Git 地址{}",
                with_url.len(),
                if scm_errors > 0 {
                    format!("，{scm_errors} 个任务解析失败/无 Git SCM")
                } else {
                    String::new()
                }
            ),
        ));

        let mut resolved_count = 0usize;
        for (repo, target) in repos.iter().zip(targets.iter_mut()) {
            let state = states.get(&repo.id);
            let scored: Vec<u8> = with_url
                .iter()
                .filter_map(|(_, url)| {
                    normalize_git_path(url)
                        .and_then(|p| repo_match_score(repo, state, &p))
                })
                .collect();
            let best_score = scored.iter().copied().max().unwrap_or(0);
            let candidates: Vec<&(JenkinsJob, String)> = with_url
                .iter()
                .filter(|(_, url)| {
                    normalize_git_path(url)
                        .and_then(|p| repo_match_score(repo, state, &p))
                        .map(|score| score == best_score)
                        .unwrap_or(false)
                })
                .collect();
            if candidates.is_empty() {
                target.reason = Some(format!(
                    "没有 SCM 地址匹配当前仓库的 Jenkins 任务（service={}）",
                    repo.service
                ));
                continue;
            }
            let mut best: Option<EffectiveBuild> = None;
            let mut job_notes: Vec<String> = Vec::new();
            for (job, _) in &candidates {
                let Some(conn) = conns.get(&job.server_id) else {
                    job_notes.push(format!("{}: Jenkins 未配置凭据", job.name));
                    continue;
                };
                match self.job_effective_builds(conn, job).await {
                    Ok(builds) => {
                        if let Some(first) = builds.into_iter().next() {
                            job_notes.push(format!(
                                "{}#{} ({})",
                                first.job.name, first.build.number, first.deploy
                            ));
                            let newer = best
                                .as_ref()
                                .map(|b| {
                                    first.build.timestamp.unwrap_or(0)
                                        > b.build.timestamp.unwrap_or(0)
                                })
                                .unwrap_or(true);
                            if newer {
                                best = Some(first);
                            }
                        }
                    }
                    Err(err) => job_notes.push(format!("{}: {}", job.name, err)),
                }
            }
            let Some(build) = best else {
                target.reason = Some(format!(
                    "匹配到任务 [{}] 但没有成功的发布构建（{}）",
                    candidates
                        .iter()
                        .map(|(j, _)| j.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    job_notes.join("; ")
                ));
                continue;
            };
            let branch = build.branch.clone();
            let commit = build.commit_sha.clone();
            target.branch = branch.clone();
            target.commit_sha = commit.clone();
            target.detail = format!(
                "Jenkins {} #{}（{}，分支 {}，commit {}）{}",
                build.job.name,
                build.build.number,
                if build.deploy.is_empty() {
                    "update"
                } else {
                    build.deploy.as_str()
                },
                branch.as_deref().unwrap_or("-"),
                short(commit.as_deref()),
                if candidates.len() > 1 {
                    format!("；其他匹配任务：{}", job_notes.join("; "))
                } else {
                    String::new()
                }
            );
            let missing = if mode == "commit" {
                if commit.is_none() {
                    Some("构建记录中没有 git commit".to_string())
                } else {
                    None
                }
            } else if branch.is_none() {
                Some("构建记录中没有 BranchName/分支信息".to_string())
            } else {
                None
            };
            match missing {
                Some(reason) => target.reason = Some(reason),
                None => {
                    target.status = "resolved".to_string();
                    resolved_count += 1;
                }
            }
        }
        steps.push(step(
            "versions",
            "解析各仓库目标版本",
            if resolved_count > 0 { "ok" } else { "failed" },
            if resolved_count > 0 {
                format!(
                    "{resolved_count}/{} 个仓库从 Jenkins 发布构建解析到目标",
                    repos.len()
                )
            } else {
                "没有任何仓库匹配到成功的 Jenkins 发布构建".to_string()
            },
        ));
        strategy_status(
            "jenkins_direct",
            "Jenkins 构建记录（直连）",
            2,
            steps,
            targets,
        )
    }

    async fn strategy_manual(
        &self,
        env: &GitEnvProfile,
        mode: &str,
        repos: &[GitRepo],
        states: &HashMap<String, RepoState>,
    ) -> Result<GitEnvStrategyPlan, AppError> {
        let mut steps = Vec::new();
        let mut targets: Vec<GitEnvTarget> = repos
            .iter()
            .map(|repo| base_target(repo, states.get(&repo.id)))
            .collect();
        let mappings = self
            .git_store
            .list_repo_env_branches(Some(&env.id))
            .await?;
        let by_repo: HashMap<&str, &str> = mappings
            .iter()
            .map(|m| (m.repo_id.as_str(), m.branch.as_str()))
            .collect();
        if mappings.is_empty() {
            steps.push(step(
                "mapping",
                "读取手动分支映射",
                "failed",
                format!(
                    "尚未为环境「{}」配置任何仓库分支映射，请在下方逐仓库指定分支",
                    env.name
                ),
            ));
            append_skipped(
                &mut steps,
                &[("mapping", "读取手动分支映射"), ("resolve", "校验仓库分支引用")],
                "mapping",
            );
            for t in &mut targets {
                t.reason = Some("未配置手动分支映射".into());
            }
            return Ok(strategy_status(
                "manual_branch",
                "手工分支映射（兜底）",
                3,
                steps,
                targets,
            ));
        }
        steps.push(step(
            "mapping",
            "读取手动分支映射",
            "ok",
            format!("已配置 {} 个仓库的分支映射", mappings.len()),
        ));
        let mut resolved = 0usize;
        for (repo, target) in repos.iter().zip(targets.iter_mut()) {
            let Some(branch) = by_repo.get(repo.id.as_str()).copied() else {
                target.reason = Some("未配置该仓库的手动分支映射".into());
                continue;
            };
            let path = PathBuf::from(&repo.path);
            target.branch = Some(branch.to_string());
            let commit = self
                .git_ops
                .resolve_commit(&path, &format!("origin/{branch}"))
                .await
                .ok();
            target.commit_sha = commit.clone();
            target.detail = format!(
                "手动映射 -> origin/{}（本地 {}）",
                branch,
                commit
                    .as_deref()
                    .map(|c| short(Some(c)))
                    .unwrap_or_else(|| "尚无引用".into())
            );
            let missing = if mode == "commit" {
                if commit.is_none() {
                    Some(format!(
                        "本地还没有 origin/{branch} 引用（先执行 Fetch 或改用分支模式）"
                    ))
                } else {
                    None
                }
            } else {
                None
            };
            match missing {
                Some(reason) => target.reason = Some(reason),
                None => {
                    target.status = "resolved".to_string();
                    resolved += 1;
                }
            }
        }
        steps.push(step(
            "resolve",
            "校验仓库分支引用",
            if resolved > 0 { "ok" } else { "failed" },
            if resolved > 0 {
                format!("{resolved}/{} 个仓库解析到可用目标", repos.len())
            } else {
                "没有仓库解析到可用目标分支".to_string()
            },
        ));
        Ok(strategy_status(
            "manual_branch",
            "手工分支映射（兜底）",
            3,
            steps,
            targets,
        ))
    }

    async fn strategy_deploy_chain(
        &self,
        env: &GitEnvProfile,
        mode: &str,
        repos: &[GitRepo],
        states: &HashMap<String, RepoState>,
        jobs: &[JenkinsJob],
        conns: &HashMap<String, JenkinsConn>,
    ) -> GitEnvStrategyPlan {
        let mut steps: Vec<GitEnvStep> = Vec::new();
        let mut targets: Vec<GitEnvTarget> = repos
            .iter()
            .map(|repo| base_target(repo, states.get(&repo.id)))
            .collect();
        let domain = env
            .domain
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let fail = |mut steps: Vec<GitEnvStep>,
                    key: &str,
                    title: &str,
                    detail: String,
                    targets: &mut Vec<GitEnvTarget>|
         -> GitEnvStrategyPlan {
            steps.push(step(key, title, "failed", detail.clone()));
            let chain = [
                ("domain", "环境域名"),
                ("dns", "DNS 解析"),
                ("cloud", "公网 IP → 华为云 ECS"),
                ("ecs", "私网 IP → ECS 实例"),
                ("jenkins_match", "ECS → Jenkins 部署构建"),
                ("versions", "解析各仓库目标版本"),
            ];
            if let Some(pos) = chain.iter().position(|(k, _)| *k == key) {
                for (k, t) in chain.iter().skip(pos + 1) {
                    steps.push(step(k, t, "skipped", "前置步骤未完成"));
                }
            }
            for t in targets.iter_mut() {
                if t.status != "resolved" && t.reason.is_none() {
                    t.reason = Some(detail.clone());
                }
            }
            let mut plan = strategy_status(
                "deploy_chain",
                "部署链路（域名→云资源→Jenkins）",
                1,
                steps,
                targets.clone(),
            );
            plan.unavailable_reason = Some(format!("{title}：{detail}"));
            plan
        };

        if domain.is_empty() {
            return fail(
                steps,
                "domain",
                "环境域名",
                format!("环境「{}」未配置域名（可在环境配置中填写）", env.name),
                &mut targets,
            );
        }
        steps.push(step("domain", "环境域名", "ok", domain.clone()));

        let lookup = tokio::net::lookup_host(format!("{domain}:443")).await;
        let mut public_ips: Vec<String> = Vec::new();
        match lookup {
            Ok(addrs) => {
                for addr in addrs {
                    let ip = addr.ip().to_string();
                    if !public_ips.contains(&ip) {
                        public_ips.push(ip);
                    }
                }
            }
            Err(err) => {
                return fail(
                    steps,
                    "dns",
                    "DNS 解析",
                    format!("域名 {domain} 解析失败：{err}"),
                    &mut targets,
                );
            }
        }
        if public_ips.is_empty() {
            return fail(
                steps,
                "dns",
                "DNS 解析",
                format!("域名 {domain} 没有解析到任何 IP"),
                &mut targets,
            );
        }
        steps.push(step(
            "dns",
            "DNS 解析",
            "ok",
            format!("{domain} → {}", public_ips.join(", ")),
        ));

        let resources = self
            .cloud_store
            .list_resources(None)
            .await
            .unwrap_or_default();
        let instances = self
            .cloud_store
            .list_instances(None)
            .await
            .unwrap_or_default();
        let mut private_ips: BTreeSet<String> = BTreeSet::new();
        let mut cloud_notes: Vec<String> = Vec::new();
        let mut elb_hits: Vec<String> = Vec::new();
        for ip in &public_ips {
            let mut matched = false;
            if let Some(eip) = resources.iter().find(|r| {
                r.resource_type == "eip"
                    && (r.name.trim() == ip
                        || r.data.get("public_ip_address").and_then(|v| v.as_str())
                            == Some(ip.as_str()))
            }) {
                if let Some(private_ip) = eip
                    .data
                    .get("private_ip_address")
                    .or_else(|| eip.data.get("private_ip"))
                    .and_then(|v| v.as_str())
                {
                    if private_ips.insert(private_ip.to_string()) {
                        cloud_notes.push(format!(
                            "EIP {ip} → {private_ip}（{}）",
                            eip.data
                                .get("alias")
                                .and_then(|v| v.as_str())
                                .unwrap_or(&eip.name)
                        ));
                    }
                    matched = true;
                }
            }
            if let Some(inst) = instances
                .iter()
                .find(|i| i.public_ip.as_deref() == Some(ip.as_str()))
            {
                if let Some(private_ip) = inst.private_ip.as_deref() {
                    if private_ips.insert(private_ip.to_string()) {
                        cloud_notes.push(format!(
                            "ECS {} 公网 {ip} → 私网 {private_ip}",
                            inst.name
                        ));
                    }
                    matched = true;
                }
            }
            if !matched {
                if let Some(elb) = resources.iter().find(|r| {
                    r.resource_type == "elb"
                        && r.data
                            .get("eips")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter().any(|e| {
                                    e.get("eip_address").and_then(|v| v.as_str())
                                        == Some(ip.as_str())
                                })
                            })
                            .unwrap_or(false)
                }) {
                    let mut member_ips: BTreeSet<String> = BTreeSet::new();
                    let mut pool_count = 0usize;
                    let mut has_member = false;
                    if let Some(pools) = elb.data.get("pools").and_then(|v| v.as_array()) {
                        for pool in pools {
                            let pool_name = pool
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let mut pool_used = false;
                            if let Some(members) =
                                pool.get("members").and_then(|v| v.as_array())
                            {
                                for member in members {
                                    if let Some(addr) =
                                        member.get("address").and_then(|v| v.as_str())
                                    {
                                        has_member = true;
                                        private_ips.insert(addr.to_string());
                                        member_ips.insert(addr.to_string());
                                        pool_used = true;
                                    }
                                }
                            }
                            if pool_used {
                                pool_count += 1;
                                cloud_notes.push(format!(
                                    "ELB {}（{ip}）pool {} → 后端成员",
                                    elb.name, pool_name
                                ));
                            }
                        }
                    }
                    if !has_member {
                        elb_hits.push(format!("ELB {}（{ip}）", elb.name));
                    } else {
                        matched = true;
                        cloud_notes.push(format!(
                            "ELB {} 后端汇总：{} 个池，私网 IP {}",
                            elb.name,
                            pool_count,
                            member_ips.into_iter().collect::<Vec<_>>().join(", ")
                        ));
                    }
                }
            }
        }
        if private_ips.is_empty() {
            let detail = if !elb_hits.is_empty() {
                format!(
                    "公网 IP 绑定在 {}；当前未采集 ELB 后端成员池，无法映射到 ECS",
                    elb_hits.join("、")
                )
            } else {
                format!(
                    "已同步的云资源（EIP/ECS/ELB）中找不到 {} 对应的 ECS（请先在云平台同步华为云资源）",
                    public_ips.join(", ")
                )
            };
            return fail(steps, "cloud", "公网 IP → 华为云 ECS", detail, &mut targets);
        }
        steps.push(step(
            "cloud",
            "公网 IP → 华为云 ECS",
            "ok",
            format!(
                "{} → 私网 IP {}",
                cloud_notes.join("; "),
                private_ips
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));

        let ecs_list: Vec<&domain::CloudInstance> = instances
            .iter()
            .filter(|i| {
                i.private_ip
                    .as_deref()
                    .map(|ip| private_ips.contains(ip))
                    .unwrap_or(false)
            })
            .collect();
        if ecs_list.is_empty() {
            return fail(
                steps,
                "ecs",
                "私网 IP → ECS 实例",
                format!(
                    "私网 IP {} 在已同步云实例中未找到对应 ECS",
                    private_ips.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
                &mut targets,
            );
        }
        let ecs_ips: BTreeSet<String> = ecs_list
            .iter()
            .filter_map(|i| i.private_ip.clone())
            .collect();
        steps.push(step(
            "ecs",
            "私网 IP → ECS 实例",
            "ok",
            format!(
                "{}（{}）",
                ecs_list
                    .iter()
                    .map(|i| format!(
                        "{} [{}]",
                        i.name,
                        i.private_ip.clone().unwrap_or_default()
                    ))
                    .collect::<Vec<_>>()
                    .join(", "),
                ecs_ips
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));

        let env_jobs = Self::env_jobs(env, jobs);
        if env_jobs.is_empty() {
            return fail(
                steps,
                "jenkins_match",
                "ECS → Jenkins 部署构建",
                format!(
                    "Jenkins 中没有 environment={} 的任务",
                    env_jenkins_name(env)
                ),
                &mut targets,
            );
        }
        // Fetch each job's config once: SCM URL plus any deployment target
        // IPs hard-coded in the job's build commands (used when the build has
        // no `server_ip` parameter, e.g. dev/test jobs).
        let mut config_infos: HashMap<String, JenkinsJobConfigInfo> = HashMap::new();
        for job in &env_jobs {
            if let Some(conn) = conns.get(&job.server_id) {
                if let Ok(info) = self.jenkins_api.get_job_config_info(conn, &job.url).await {
                    config_infos.insert(job.id.clone(), info);
                }
            }
        }
        let mut matched: Vec<(JenkinsJob, EffectiveBuild, String)> = Vec::new();
        let mut scan_errors: Vec<String> = Vec::new();
        for job in &env_jobs {
            let Some(conn) = conns.get(&job.server_id) else {
                continue;
            };
            match self.jenkins_api.list_builds(conn, &job.url, 15).await {
                Ok(builds) => {
                    let mut chosen: Option<(EffectiveBuild, String)> = None;
                    for build in builds.iter() {
                        if build.building || build.result.as_deref() != Some("SUCCESS") {
                            continue;
                        }
                        let deploy = param_ci(&build.parameters, "Deploy").unwrap_or("");
                        if deploy.eq_ignore_ascii_case("restart") {
                            continue;
                        }
                        let (target_ips, source_label) =
                            if let Some(server_ip) = param_ci(&build.parameters, "server_ip") {
                                (
                                    server_ip
                                        .split_whitespace()
                                        .map(str::to_string)
                                        .collect::<Vec<_>>(),
                                    "server_ip",
                                )
                            } else {
                                (
                                    config_infos
                                        .get(&job.id)
                                        .map(|info| info.deploy_ips.clone())
                                        .unwrap_or_default(),
                                    "任务配置目标 IP",
                                )
                            };
                        if target_ips.is_empty()
                            || !target_ips.iter().any(|ip| ecs_ips.contains(ip))
                        {
                            continue;
                        }
                        if let Some(effective) =
                            effective_success_build(self, conn, job, build).await
                        {
                            chosen = Some((
                                effective,
                                format!(
                                    "{}={}",
                                    source_label,
                                    target_ips.join(" ")
                                ),
                            ));
                            break;
                        }
                    }
                    if let Some((effective, param_note)) = chosen {
                        matched.push(((*job).clone(), effective, param_note));
                    }
                }
                Err(err) => scan_errors.push(format!("{}: {}", job.name, err)),
            }
        }
        if matched.is_empty() {
            let detail = format!(
                "扫描 {} 个环境任务最近构建，server_ip 参数及任务配置中的部署目标 IP 均未命中 ECS 私网 IP {}（{}）",
                env_jobs.len(),
                ecs_ips.iter().cloned().collect::<Vec<_>>().join(", "),
                if scan_errors.is_empty() {
                    "构建参数/任务配置缺目标 IP，或最近构建非 update".to_string()
                } else {
                    format!("部分任务读取失败：{}", scan_errors.join("; "))
                }
            );
            return fail(
                steps,
                "jenkins_match",
                "ECS → Jenkins 部署构建",
                detail,
                &mut targets,
            );
        }
        steps.push(step(
            "jenkins_match",
            "ECS → Jenkins 部署构建",
            "ok",
            matched
                .iter()
                .map(|(job, build, server_ip)| {
                    format!(
                        "{} #{} ({}) -> {}",
                        job.name,
                        build.build.number,
                        server_ip.trim(),
                        build
                            .commit_sha
                            .as_deref()
                            .map(|c| short(Some(c)))
                            .unwrap_or_else(|| "-".into())
                    )
                })
                .collect::<Vec<_>>()
                .join("; "),
        ));

        let mut scm_map: HashMap<String, Option<String>> = HashMap::new();
        for (job, _, _) in &matched {
            let url = config_infos
                .get(&job.id)
                .and_then(|info| info.scm_url.clone());
            scm_map.entry(job.id.clone()).or_insert(url);
        }
        let mut resolved_count = 0usize;
        for (repo, target) in repos.iter().zip(targets.iter_mut()) {
            let state = states.get(&repo.id);
            let candidate = matched
                .iter()
                .filter_map(|item| {
                    let score = scm_map
                        .get(&item.0.id)
                        .and_then(|u| u.as_deref())
                        .and_then(normalize_git_path)
                        .and_then(|p| repo_match_score(repo, state, &p))?;
                    Some((score, item))
                })
                .max_by_key(|(score, _)| *score)
                .map(|(_, item)| item);
            let Some((job, build, _)) = candidate else {
                target.reason = Some(format!(
                    "部署链路命中的任务 [{}] 的 SCM 地址未匹配到本地仓库（service={}）",
                    matched
                        .iter()
                        .map(|(j, _, _)| j.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    repo.service
                ));
                continue;
            };
            let branch = build.branch.clone();
            let commit = build.commit_sha.clone();
            target.branch = branch.clone();
            target.commit_sha = commit.clone();
            target.detail = format!(
                "部署链路：{} #{}（{}，分支 {}，commit {}）",
                job.name,
                build.build.number,
                if build.deploy.is_empty() {
                    "update"
                } else {
                    build.deploy.as_str()
                },
                branch.as_deref().unwrap_or("-"),
                short(commit.as_deref())
            );
            let missing = if mode == "commit" {
                if commit.is_none() {
                    Some("构建记录中没有 git commit".to_string())
                } else {
                    None
                }
            } else if branch.is_none() {
                Some("构建记录中没有 BranchName/分支信息".to_string())
            } else {
                None
            };
            match missing {
                Some(reason) => target.reason = Some(reason),
                None => {
                    target.status = "resolved".to_string();
                    resolved_count += 1;
                }
            }
        }
        steps.push(step(
            "versions",
            "解析各仓库目标版本",
            if resolved_count > 0 { "ok" } else { "failed" },
            if resolved_count > 0 {
                format!("{resolved_count}/{} 个仓库解析到目标", repos.len())
            } else {
                "部署构建的 SCM 地址没有匹配到本地仓库".to_string()
            },
        ));
        strategy_status(
            "deploy_chain",
            "部署链路（域名→云资源→Jenkins）",
            1,
            steps,
            targets,
        )
    }

    pub async fn apply_git_env_plan(
        &self,
        env_ref: &str,
        mode: &str,
        strategy_id: &str,
        discard: bool,
        dry_run: bool,
        opts: &OperationOptions,
    ) -> Result<GitEnvApplyResult, AppError> {
        let plan = self.resolve_git_env_plan(env_ref, mode).await?;
        let strategy = plan
            .strategies
            .iter()
            .find(|s| s.id == strategy_id)
            .ok_or_else(|| AppError::InvalidInput(format!("unknown strategy '{strategy_id}'")))?;
        let resolved: Vec<&GitEnvTarget> = strategy
            .targets
            .iter()
            .filter(|t| t.status == "resolved")
            .collect();
        if resolved.is_empty() {
            return Err(AppError::InvalidInput(format!(
                "策略「{}」当前不可用：{}",
                strategy.title,
                strategy
                    .unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "没有解析到任何仓库目标".into())
            )));
        }
        let repos = self.git_store.list_git_repos().await?;
        let mut items = Vec::new();
        for target in resolved {
            let Some(repo) = repos.iter().find(|r| r.id == target.repo_id) else {
                continue;
            };
            let path = PathBuf::from(&repo.path);
            let before = self.git_ops.status(&path).await.ok();
            let previous_head = before.as_ref().and_then(|s| s.head.clone());
            let branch = target.branch.clone();
            let commit = target.commit_sha.clone();
            let command_text = if mode == "branch" {
                format!(
                    "git switch-branch --repo {} --branch {}{}",
                    repo.name,
                    branch.clone().unwrap_or_default(),
                    if discard { " --discard" } else { "" }
                )
            } else {
                format!(
                    "git switch --repo {} --rev {}{}",
                    repo.name,
                    commit.clone().unwrap_or_default(),
                    if discard { " --discard" } else { "" }
                )
            };
            if dry_run {
                items.push(GitEnvApplyItem {
                    repo_id: repo.id.clone(),
                    repo_name: repo.name.clone(),
                    path: repo.path.clone(),
                    ok: true,
                    dry_run: true,
                    previous_head,
                    new_head: commit.clone(),
                    branch: branch.clone(),
                    message: if mode == "branch" {
                        format!(
                            "将切到分支 {}{}（先 Fetch 再解析 origin/{}）",
                            branch.clone().unwrap_or_default(),
                            if discard { "，并丢弃已修改工作区" } else { "" },
                            branch.clone().unwrap_or_default()
                        )
                    } else {
                        format!(
                            "将切到 commit {}{}",
                            commit.clone().unwrap_or_default(),
                            if discard { "，并丢弃已修改工作区" } else { "" }
                        )
                    },
                });
                continue;
            }
            if let Err(err) = self
                .authorize_operation("git", &repo.name, &command_text, opts)
                .await
            {
                items.push(GitEnvApplyItem {
                    repo_id: repo.id.clone(),
                    repo_name: repo.name.clone(),
                    path: repo.path.clone(),
                    ok: false,
                    dry_run: false,
                    previous_head,
                    new_head: None,
                    branch,
                    message: err.to_string(),
                });
                continue;
            }
            let auth = self.gitlab_git_auth(repo.account_id.as_deref()).await;
            if let Err(err) = self.git_ops.fetch(&path, &repo.remote, auth.as_ref()).await {
                let message = format!("fetch 失败：{err}");
                self.record_activity(
                    &opts.actor,
                    "git_switch_failed",
                    &repo.name,
                    Some(&command_text),
                    false,
                    None,
                    &message,
                )
                .await;
                items.push(GitEnvApplyItem {
                    repo_id: repo.id.clone(),
                    repo_name: repo.name.clone(),
                    path: repo.path.clone(),
                    ok: false,
                    dry_run: false,
                    previous_head,
                    new_head: None,
                    branch,
                    message,
                });
                continue;
            }
            let outcome = if mode == "branch" {
                self.git_ops
                    .switch_to_branch(&path, branch.as_deref().unwrap_or(""), discard)
                    .await
            } else {
                self.git_ops
                    .switch_detach(&path, commit.as_deref().unwrap_or(""), discard)
                    .await
            };
            match outcome {
                Ok(outcome) => {
                    let after = self.git_ops.status(&path).await.ok();
                    let summary = format!(
                        "{} -> {}{}",
                        short(outcome.previous_head.as_deref()),
                        short(Some(&outcome.new_head)),
                        if mode == "branch" {
                            format!(
                                "（分支 {}，环境策略 {}）",
                                branch.clone().unwrap_or_default(),
                                strategy.id
                            )
                        } else {
                            format!("（环境策略 {}）", strategy.id)
                        }
                    );
                    self.record_activity(
                        &opts.actor,
                        "git_switch",
                        &repo.name,
                        Some(&command_text),
                        true,
                        None,
                        &summary,
                    )
                    .await;
                    items.push(GitEnvApplyItem {
                        repo_id: repo.id.clone(),
                        repo_name: repo.name.clone(),
                        path: repo.path.clone(),
                        ok: true,
                        dry_run: false,
                        previous_head: outcome.previous_head,
                        new_head: Some(outcome.new_head),
                        branch: outcome.branch.or(branch),
                        message: after
                            .and_then(|s| s.subject)
                            .unwrap_or_else(|| "切换成功".to_string()),
                    });
                }
                Err(err) => {
                    let message = err.to_string();
                    self.record_activity(
                        &opts.actor,
                        "git_switch_failed",
                        &repo.name,
                        Some(&command_text),
                        false,
                        None,
                        &message,
                    )
                    .await;
                    items.push(GitEnvApplyItem {
                        repo_id: repo.id.clone(),
                        repo_name: repo.name.clone(),
                        path: repo.path.clone(),
                        ok: false,
                        dry_run: false,
                        previous_head,
                        new_head: None,
                        branch,
                        message,
                    });
                }
            }
        }
        Ok(GitEnvApplyResult {
            env_id: plan.env.id,
            env_name: plan.env.name,
            mode: plan.mode,
            strategy_id: strategy_id.to_string(),
            dry_run,
            discard,
            items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(name: &str, service: &str) -> GitRepo {
        GitRepo {
            id: name.to_string(),
            name: name.to_string(),
            path: format!("D:/workspace/{name}"),
            service: service.to_string(),
            remote: "origin".to_string(),
            account_id: None,
            created_at: 0,
            last_fetch_at: None,
            last_fetch_ok: None,
            last_fetch_error: None,
        }
    }

    #[test]
    fn env_targets_supports_comma_aliases() {
        let env = GitEnvProfile {
            id: "1".into(),
            name: "prod".into(),
            domain: String::new(),
            jenkins_env: "hw-prod, prod".into(),
            created_at: 0,
        };
        assert_eq!(env_jenkins_targets(&env), vec!["hw-prod", "prod"]);
    }

    #[test]
    fn scm_matching_exact_alnum_and_containment() {
        let r = repo("xchd_sys_server", "xchd_sys_server");
        assert_eq!(repo_match_score(&r, None, "erp/xchd_sys_server"), Some(3));
        assert_eq!(
            repo_match_score(&r, None, "erp/xchd-sys-server"),
            Some(3)
        );
        let r2 = repo("xchd_web", "xchd_web");
        assert_eq!(
            repo_match_score(&r2, None, "xc_client/xchd_web_v2"),
            Some(2)
        );
        // No accidental match between similarly named databases.
        let r3 = repo("xchd_sys_server", "xchd_sys_server");
        assert_eq!(repo_match_score(&r3, None, "erp/xchd_sys_py_server"), None);
    }
}

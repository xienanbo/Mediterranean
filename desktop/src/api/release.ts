import { invoke } from "@tauri-apps/api/core";
import type {
  GitCommit,
  GitEnvApplyResult,
  GitEnvPlan,
  GitEnvProfile,
  GitFetchReport,
  GitLabAccountInfo,
  GitRepo,
  GitRepoView,
  GitSwitchResult,
  JenkinsBuild,
  JenkinsJob,
  JenkinsServer,
  JenkinsSyncResult,
  RepoCommitCount,
  RepoEnvBranch,
} from "./types";

// ---------------------------------------------------------------------------
// Jenkins
// ---------------------------------------------------------------------------

export interface JenkinsServerInput {
  name: string;
  url: string;
  username: string;
  token: string | null;
  verifyTls: boolean;
}

export interface JenkinsServerUpdateInput extends JenkinsServerInput {
  serverRef: string;
}

export function listJenkinsServers(): Promise<JenkinsServer[]> {
  return invoke<JenkinsServer[]>("list_jenkins_servers");
}

export function addJenkinsServer(input: JenkinsServerInput): Promise<JenkinsServer> {
  return invoke<JenkinsServer>("add_jenkins_server", { ...input });
}

export function updateJenkinsServer(input: JenkinsServerUpdateInput): Promise<JenkinsServer> {
  return invoke<JenkinsServer>("update_jenkins_server", { ...input });
}

export function removeJenkinsServer(server: string): Promise<JenkinsServer> {
  return invoke<JenkinsServer>("remove_jenkins_server", { server });
}

export function testJenkinsServer(server: string): Promise<string> {
  return invoke<string>("test_jenkins_server", { server });
}

export function syncJenkins(server: string | null): Promise<JenkinsSyncResult> {
  return invoke<JenkinsSyncResult>("sync_jenkins", { server });
}

export function listJenkinsJobs(filters: {
  env: string | null;
  service: string | null;
  search: string | null;
}): Promise<JenkinsJob[]> {
  return invoke<JenkinsJob[]>("list_jenkins_jobs", { ...filters });
}

export function jenkinsJobBuilds(job: string, limit: number): Promise<JenkinsBuild[]> {
  return invoke<JenkinsBuild[]>("jenkins_job_builds", { job, limit });
}

// ---------------------------------------------------------------------------
// Local git repositories
// ---------------------------------------------------------------------------

export interface GitRepoInput {
  name: string;
  path: string;
  service: string | null;
  remote: string | null;
}

export interface GitRepoUpdateInput extends GitRepoInput {
  repoRef: string;
}

export interface GitSwitchParams {
  repo: string;
  rev: string | null;
  env: string | null;
  discard: boolean;
  dryRun: boolean;
}

export function listGitRepos(): Promise<GitRepo[]> {
  return invoke<GitRepo[]>("list_git_repos");
}

export function listGitRepoStatuses(): Promise<GitRepoView[]> {
  return invoke<GitRepoView[]>("list_git_repo_statuses");
}

export function listGitRepoCommitCounts(): Promise<RepoCommitCount[]> {
  return invoke<RepoCommitCount[]>("list_git_repo_commit_counts");
}

export function addGitRepo(input: GitRepoInput): Promise<GitRepo> {
  return invoke<GitRepo>("add_git_repo", { ...input });
}

export function updateGitRepo(input: GitRepoUpdateInput): Promise<GitRepo> {
  return invoke<GitRepo>("update_git_repo", { ...input });
}

export function removeGitRepo(name: string): Promise<GitRepo> {
  return invoke<GitRepo>("remove_git_repo", { name });
}

export function fetchGitRepos(repo: string | null = null): Promise<GitFetchReport[]> {
  return invoke<GitFetchReport[]>("fetch_git_repos", { repo });
}

export function gitRepoLog(repo: string, limit = 15): Promise<GitCommit[]> {
  return invoke<GitCommit[]>("git_repo_log", { repo, limit });
}

export function switchGitRepo(params: GitSwitchParams): Promise<GitSwitchResult> {
  return invoke<GitSwitchResult>("switch_git_repo", { ...params });
}

// ---------------------------------------------------------------------------
// GitLab accounts
// ---------------------------------------------------------------------------

export interface GitLabAccountInput {
  name: string;
  url: string;
  token: string;
  localDir: string;
  verifyTls: boolean;
}

export interface GitLabAccountUpdateInput {
  accountRef: string;
  name: string;
  url: string;
  token: string | null;
  localDir: string;
  verifyTls: boolean;
}

export interface GitLabAccountTestDraftInput {
  existingId: string | null;
  url: string;
  token: string | null;
  verifyTls: boolean;
}

export function listGitLabAccounts(): Promise<GitLabAccountInfo[]> {
  return invoke<GitLabAccountInfo[]>("list_gitlab_accounts");
}

export function addGitLabAccount(input: GitLabAccountInput): Promise<GitLabAccountInfo> {
  return invoke<GitLabAccountInfo>("add_gitlab_account", { ...input });
}

export function updateGitLabAccount(input: GitLabAccountUpdateInput): Promise<GitLabAccountInfo> {
  return invoke<GitLabAccountInfo>("update_gitlab_account", { ...input });
}

export function removeGitLabAccount(accountRef: string): Promise<GitLabAccountInfo> {
  return invoke<GitLabAccountInfo>("remove_gitlab_account", { accountRef });
}

export function testGitLabAccount(accountRef: string): Promise<string> {
  return invoke<string>("test_gitlab_account", { accountRef });
}

export function testGitLabAccountDraft(input: GitLabAccountTestDraftInput): Promise<string> {
  return invoke<string>("test_gitlab_account_draft", { ...input });
}

// ---------------------------------------------------------------------------
// Git environment profiles
// ---------------------------------------------------------------------------

export function listGitEnvs(): Promise<GitEnvProfile[]> {
  return invoke<GitEnvProfile[]>("list_git_envs");
}

export function saveGitEnv(input: {
  id: string | null;
  name: string;
  domain: string;
  jenkinsEnv: string;
}): Promise<GitEnvProfile> {
  return invoke<GitEnvProfile>("save_git_env", { ...input });
}

export function removeGitEnv(reference: string): Promise<void> {
  return invoke("remove_git_env", { reference });
}

export function listRepoEnvBranches(envRef: string): Promise<RepoEnvBranch[]> {
  return invoke<RepoEnvBranch[]>("list_repo_env_branches", { envRef });
}

export function setRepoEnvBranch(
  repoRef: string,
  envRef: string,
  branch: string | null,
): Promise<void> {
  return invoke("set_repo_env_branch", { repoRef, envRef, branch });
}

export function resolveGitEnvPlan(envRef: string, mode: string): Promise<GitEnvPlan> {
  return invoke<GitEnvPlan>("resolve_git_env_plan", { envRef, mode });
}

export function applyGitEnvPlan(input: {
  envRef: string;
  mode: string;
  strategyId: string;
  discard: boolean;
  dryRun: boolean;
}): Promise<GitEnvApplyResult> {
  return invoke<GitEnvApplyResult>("apply_git_env_plan", { ...input });
}

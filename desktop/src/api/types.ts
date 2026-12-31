/**
 * Shared DTO types mirrored from the Rust backend.
 * Keep IPC field names identical to the serde structs in `crates/domain` and
 * `crates/application`.
 */

export interface HostAuth {
  type: "password" | "private_key" | "none";
  secret_ref?: string;
  path?: string;
  passphrase_ref?: string | null;
}

export interface Host {
  id: string;
  name: string;
  address: string;
  port: number;
  username: string;
  auth?: HostAuth;
  tags: string[];
  managed_by?: string | null;
  cloud_account_id?: string | null;
  cloud_provider?: string | null;
  cloud_instance_id?: string | null;
}

export interface PolicyRule {
  id: string;
  description: string;
  pattern: string;
  effect: "deny" | "require_confirm";
  hosts: string[];
}

export interface KnownHost {
  host: string;
  port: number;
  fingerprint: string;
  updated_at: string;
}

export interface ImportSummary {
  path: string;
  total_entries: number;
  added: string[];
  skipped: { name: string; reason: string }[];
}

export interface ExecResult {
  stdout: string;
  stderr: string;
  exit_code: number;
}

export interface ApprovalRequest {
  id: string;
  kind: string;
  target: string;
  command: string;
  rule_id: string;
  reason: string;
  status: string;
  created_at: number;
  expires_at: number;
  decided_at?: number | null;
  decided_via?: string | null;
  consumed_at?: number | null;
}

export interface PromptEvent {
  id: string;
  kind: string;
  title: string;
  message: string;
  host?: string;
  command?: string;
  rule_id?: string;
  reason?: string;
}

export interface ActivityRecord {
  id: number;
  ts: number;
  actor: string;
  kind: string;
  target: string;
  command?: string | null;
  ok: boolean;
  exit_code?: number | null;
  summary: string;
}

export interface NotificationChannel {
  id: string;
  name: string;
  kind: string;
  url: string;
  has_secret: boolean;
  created_at: string;
  updated_at: string;
}

export interface AlertRule {
  id: string;
  name: string;
  event_types: string[];
  channel_ids: string[];
  cooldown_seconds: number;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface AlertDelivery {
  channel_id: string;
  channel_name: string;
  kind: string;
  ok: boolean;
  error: string | null;
}

export interface AlertRecord {
  id: string;
  rule_id: string | null;
  rule_name: string | null;
  event_type: string;
  severity: string;
  title: string;
  message: string;
  dedup_key: string;
  deliveries: AlertDelivery[];
  created_at: string;
}

export interface AlertTriggerResult {
  event_type: string;
  matched_rules: number;
  suppressed: number;
  alerts: AlertRecord[];
}

export interface JenkinsJobNaming {
  id: string;
  server_id: string;
  name: string;
  full_name: string;
  /** Jenkins Dashboard view/group name; empty for older synced rows. */
  group?: string | null;
}

export interface JenkinsServer {
  id: string;
  name: string;
  url: string;
  username: string;
  verify_tls: boolean;
  created_at?: number;
}

export type JenkinsServerInfo = JenkinsServer;

export interface JenkinsJob extends JenkinsJobNaming {
  url: string;
  color?: string | null;
  service: string;
  environment: string;
  last_build_number?: number | null;
  last_build_result?: string | null;
  last_success_number?: number | null;
  last_success_time?: number | null;
  last_success_duration_ms?: number | null;
  last_failure_number?: number | null;
  last_failure_time?: number | null;
  last_duration_ms?: number | null;
  synced_at: number;
}

export interface JenkinsChange {
  commit_id?: string | null;
  author?: string | null;
  message: string;
}

export interface JenkinsBuild {
  number: number;
  result?: string | null;
  building: boolean;
  timestamp?: number | null;
  duration_ms?: number | null;
  url?: string | null;
  parameters: Record<string, string>;
  commit_sha?: string | null;
  branch?: string | null;
  triggered_by?: string | null;
  changes: JenkinsChange[];
}

export interface JenkinsSyncResult {
  total_jobs: number;
  servers?: unknown[];
}

export interface GitStatus {
  branch?: string | null;
  head?: string | null;
  subject?: string | null;
  detached: boolean;
  dirty: boolean;
  untracked: boolean;
  changes: string[];
}

export interface GitRepo {
  id: string;
  name: string;
  path: string;
  service: string;
  remote: string;
  account_id?: string | null;
  created_at?: number;
  last_fetch_at?: number | null;
  last_fetch_ok?: boolean | null;
  last_fetch_error?: string | null;
}

export type GitRepoInfo = GitRepo;

export interface GitRepoView extends GitRepo {
  status?: GitStatus | null;
  error?: string | null;
}

export interface RepoCommitCount {
  repo_id: string;
  commits: number;
}

export interface GitCommit {
  hash: string;
  short_hash: string;
  author: string;
  timestamp_ms: number;
  subject: string;
}

export interface GitFetchReport {
  repo_id?: string;
  repo_name: string;
  path?: string;
  fetched_at?: number;
  fetch_output?: string;
  head_before?: string | null;
  head_after?: string | null;
  fast_forwarded?: boolean;
  ok: boolean;
  note: string;
  error?: string | null;
}

export interface GitSwitchResult {
  repo_id?: string;
  repo_name: string;
  previous_head?: string | null;
  new_head: string;
  source: string;
  job_name?: string | null;
  build_number?: number | null;
  dry_run: boolean;
  subject?: string | null;
}

export interface GitLabAccountInfo {
  id: string;
  name: string;
  url: string;
  local_dir: string;
  verify_tls: boolean;
  created_at?: number;
}

export interface GitLabSyncFailure {
  project: string;
  error: string;
}

export interface GitLabSyncResult {
  account_id: string;
  account_name: string;
  local_dir: string;
  total_projects: number;
  cloned: string[];
  adopted: string[];
  failed: GitLabSyncFailure[];
}

export interface GitLabSyncProgress {
  account_id: string;
  account_name: string;
  phase: "listing" | "syncing" | "scanning" | "done" | string;
  total: number;
  processed: number;
  current: string | null;
  cloned: number;
  adopted: number;
  failed: number;
  message: string;
}

export interface GitEnvProfile {
  id: string;
  name: string;
  domain: string;
  jenkins_env: string;
  created_at: number;
}

export interface GitEnvStep {
  key: string;
  title: string;
  status: string;
  detail: string;
}

export interface GitEnvTarget {
  repo_id: string;
  repo_name: string;
  repo_path: string;
  service: string;
  status: string;
  branch?: string | null;
  commit_sha?: string | null;
  detail: string;
  reason?: string | null;
  current_branch?: string | null;
  current_head?: string | null;
  dirty: boolean;
}

export interface GitEnvStrategyPlan {
  id: string;
  title: string;
  priority: number;
  status: string;
  unavailable_reason?: string | null;
  steps: GitEnvStep[];
  targets: GitEnvTarget[];
}

export interface GitEnvPlan {
  env: GitEnvProfile;
  mode: string;
  strategies: GitEnvStrategyPlan[];
}

export interface GitEnvApplyItem {
  repo_id: string;
  repo_name: string;
  path: string;
  ok: boolean;
  dry_run: boolean;
  previous_head?: string | null;
  new_head?: string | null;
  branch?: string | null;
  message: string;
}

export interface GitEnvApplyResult {
  env_id: string;
  env_name: string;
  mode: string;
  strategy_id: string;
  dry_run: boolean;
  discard: boolean;
  items: GitEnvApplyItem[];
}

export interface RepoEnvBranch {
  repo_id: string;
  env_id: string;
  branch: string;
  updated_at: number;
}

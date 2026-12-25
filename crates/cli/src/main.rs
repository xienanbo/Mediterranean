use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::{AppError, ExecOptions};
use async_trait::async_trait;
use clap::{Args, Parser, Subcommand};
use domain::{PolicyCheckInput, PolicyDecision};
use ports::{ConfirmOutcome, ConfirmRequest, Confirmer, HostKeyApprover, PortError};
use serde::Serialize;
use serde_json::{Value, json};

mod agent;
mod guide;
mod manifest;

const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_INVALID_INPUT: i32 = 2;
const EXIT_NEEDS_CONFIRMATION: i32 = 3;
const EXIT_POLICY_DENIED: i32 = 4;

#[derive(Parser, Debug)]
#[command(
    name = "mediterranean",
    version,
    about = "Mediterranean: AI-callable cross-platform ops workbench"
)]
struct Cli {
    /// Output machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
    /// Data directory (defaults to the OS application data directory)
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Manage hosts
    Host {
        #[command(subcommand)]
        command: HostCmd,
    },
    /// Execute a command on a host (goes through the policy gate)
    Exec(ExecArgs),
    /// Inspect the command safety policy
    Policy {
        #[command(subcommand)]
        command: PolicyCmd,
    },
    /// Manage encrypted credentials
    Vault {
        #[command(subcommand)]
        command: VaultCmd,
    },
    /// Manage trusted host key fingerprints (known_hosts)
    KnownHosts {
        #[command(subcommand)]
        command: KnownHostsCmd,
    },
    /// Run built-in shell program modules (system overview, log view, files, arthas)
    Module {
        #[command(subcommand)]
        command: ModuleCmd,
    },
    /// Manage cloud accounts, sync instances/costs and inspect host links (aliyun/huawei/tencent)
    Cloud {
        #[command(subcommand)]
        command: CloudCmd,
    },
    /// Manage service registries (Nacos) and sync services/instances
    Registry {
        #[command(subcommand)]
        command: RegistryCmd,
    },
    /// Jenkins: inspect jobs, recent builds and last successful release commits
    Jenkins {
        #[command(subcommand)]
        command: JenkinsCmd,
    },
    /// Local Git repos: status, fetch, log and switch to release commits
    Git {
        #[command(subcommand)]
        command: GitCmd,
    },
    /// Unified architecture graph (cloud instances + hosts + registry services)
    Architecture {
        #[command(subcommand)]
        command: ArchitectureCmd,
    },
    /// Manage notification channels, alert rules and alert history
    Alert {
        #[command(subcommand)]
        command: AlertCmd,
    },
    /// Print the self-description manifest (JSON)
    Manifest,
    /// Print embedded topic guides for AI/operators
    Guide {
        /// Topic name (omit to list available topics)
        topic: Option<String>,
    },
    /// Print current workspace context (hosts, counts, pending approvals, versions)
    Context,
    /// Manage AI-agent onboarding files (skill, rules, memory pointer)
    Agent {
        #[command(subcommand)]
        command: AgentCmd,
    },
    /// Review or decide pending human approval requests
    Approval {
        #[command(subcommand)]
        command: ApprovalCmd,
    },
    /// Show recent execution activity (CLI and desktop)
    Activity {
        #[command(subcommand)]
        command: ActivityCmd,
    },
}

#[derive(Subcommand, Debug)]
enum AgentCmd {
    /// Install this CLI into the per-user bin directory, add it to PATH and configure AI agents
    Install(AgentInstallArgs),
    /// Generate and install the Mediterranean skill, rules block and memory pointer
    Setup(AgentSetupArgs),
    /// Check whether generated agent files exist and match this CLI version
    Check(AgentCheckArgs),
    /// Print a generated artifact without writing files
    Print {
        /// Artifact: skill | rules | memory | bootstrap
        #[arg(long)]
        kind: String,
    },
    /// Print the bootstrap document (same content as repo agent/bootstrap.md)
    Bootstrap,
}

#[derive(Args, Debug)]
struct AgentInstallArgs {
    /// Install directory (defaults to %LOCALAPPDATA%\Mediterranean\bin on Windows)
    #[arg(long, value_name = "DIR")]
    install_dir: Option<PathBuf>,
    /// Target agent: claude | cursor | codex | generic (omit to auto-detect from existing dirs)
    #[arg(long)]
    target: Option<String>,
    /// Scope: user (home directory) | project (current directory)
    #[arg(long, default_value = "user")]
    scope: String,
    /// Override the scope root directory
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,
    /// Do not add the install directory to the user PATH
    #[arg(long)]
    skip_path: bool,
    /// Only install the CLI binary and PATH, skip agent setup
    #[arg(long)]
    skip_setup: bool,
}

#[derive(Args, Debug)]
struct AgentSetupArgs {
    /// Target agent: claude | cursor | codex | generic (omit to auto-detect from existing dirs)
    #[arg(long)]
    target: Option<String>,
    /// Scope: user (home directory) | project (current directory)
    #[arg(long, default_value = "user")]
    scope: String,
    /// Show planned file changes without writing anything
    #[arg(long)]
    dry_run: bool,
    /// Override the scope root directory (defaults to home dir or current dir)
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct AgentCheckArgs {
    /// Expected target agent (optional; defaults to the installed state's target)
    #[arg(long)]
    target: Option<String>,
    /// Scope: user | project
    #[arg(long, default_value = "user")]
    scope: String,
    /// Override the scope root directory
    #[arg(long, value_name = "DIR")]
    root: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum ApprovalCmd {
    /// List approval requests (pending and recent)
    List {
        /// Only show pending, unexpired requests
        #[arg(long)]
        pending: bool,
        /// Max records (default 50, max 200)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Approve a pending request (interactive terminal only)
    Approve {
        /// Approval id from confirmation_required error.details.approval_id
        id: String,
    },
    /// Deny a pending request (interactive terminal only)
    Deny {
        /// Approval id from confirmation_required error.details.approval_id
        id: String,
    },
}

#[derive(Subcommand, Debug)]
enum ActivityCmd {
    /// List recent execution activity
    List {
        /// Max records (default 100, max 500)
        #[arg(long)]
        limit: Option<u32>,
    },
}

#[derive(Subcommand, Debug)]
enum HostCmd {
    /// Register a host
    Add(HostAddArgs),
    /// Update an existing host (only provided fields change; omitted credentials keep the current one)
    Edit(HostEditArgs),
    /// List hosts
    List,
    /// Remove a host
    Remove {
        /// Host id or name
        host: String,
    },
    /// Test SSH connectivity and host key verification (saved host, or unsaved parameters with --address)
    Test(HostTestArgs),
    /// Import hosts from an OpenSSH config file (default: ~/.ssh/config)
    Import {
        /// Path to the ssh config file
        #[arg(long, value_name = "PATH")]
        file: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum KnownHostsCmd {
    /// List trusted host key fingerprints
    List,
    /// Forget a trusted host key fingerprint
    Remove {
        /// Host address
        host: String,
        /// SSH port
        #[arg(long, default_value_t = 22)]
        port: u16,
    },
}

#[derive(Subcommand, Debug)]
enum ModuleCmd {
    /// List built-in modules with their parameters (self-describing)
    List,
    /// Run a module on a host (goes through the policy gate)
    Run {
        /// Module name: system-overview | log-view | files | arthas | runtime-snapshot
        name: String,
        /// Host id or name
        #[arg(long)]
        host: String,
        /// JSON object with module parameters
        #[arg(long, default_value = "{}")]
        params: String,
        /// Approval id obtained after a human approved a prior confirmation_required
        #[arg(long, value_name = "ID")]
        approval: Option<String>,
        /// Timeout per remote command in seconds (default 120; 0 = no limit)
        #[arg(long, default_value_t = 120)]
        timeout: u64,
    },
}

#[derive(Subcommand, Debug)]
enum CloudCmd {
    /// Manage cloud accounts
    Account {
        #[command(subcommand)]
        command: CloudAccountCmd,
    },
    /// Sync cloud instances (and optionally cost for a period) for one or all accounts
    Sync {
        /// Account name or id (default: all accounts)
        #[arg(long)]
        account: Option<String>,
        /// Also fetch cost for this billing period (YYYY-MM)
        #[arg(long)]
        period: Option<String>,
    },
    /// List synced cloud instances and their auto-linked hosts
    Instances {
        /// Filter by account name or id
        #[arg(long)]
        account: Option<String>,
    },
    /// Query cloud account cost for a billing period (YYYY-MM)
    Cost {
        /// Account name or id
        #[arg(long)]
        account: String,
        /// Billing period (YYYY-MM)
        #[arg(long)]
        period: String,
        /// Ignore cached result and fetch from provider
        #[arg(long)]
        refresh: bool,
    },
}

#[derive(Subcommand, Debug)]
enum CloudAccountCmd {
    /// Add a cloud account (secret key is stored encrypted in the vault)
    Add {
        /// Unique account name
        #[arg(long)]
        name: String,
        /// Provider: aliyun | huawei | tencent
        #[arg(long)]
        provider: String,
        /// AccessKey ID / SecretId
        #[arg(long)]
        access_key_id: String,
        /// AccessKey Secret / SecretKey (stored encrypted)
        #[arg(long)]
        secret_access_key: Option<String>,
        /// Read the secret key from stdin
        #[arg(long, conflicts_with = "secret_access_key")]
        secret_access_key_stdin: bool,
        /// Comma-separated region list (optional; empty = provider default / auto-discover)
        #[arg(long, value_delimiter = ',')]
        regions: Vec<String>,
    },
    /// Update an existing cloud account (omitted secret keeps the stored one)
    Edit(CloudAccountEditArgs),
    /// List cloud accounts
    List,
    /// Remove a cloud account (also deletes its synced instances/costs and secret)
    Remove {
        /// Account name or id
        reference: String,
    },
    /// Test cloud API connectivity (saved account, or unsaved parameters)
    Test(CloudAccountTestArgs),
}

#[derive(Args, Debug)]
struct CloudAccountEditArgs {
    /// Account name or id
    reference: String,
    /// New unique account name
    #[arg(long)]
    name: Option<String>,
    /// New provider: aliyun | huawei | tencent
    #[arg(long)]
    provider: Option<String>,
    /// New AccessKey ID / SecretId
    #[arg(long)]
    access_key_id: Option<String>,
    /// New secret key (stored encrypted; omit to keep the current one)
    #[arg(long)]
    secret_access_key: Option<String>,
    /// Read the new secret key from stdin
    #[arg(long, conflicts_with = "secret_access_key")]
    secret_access_key_stdin: bool,
    /// Replace comma-separated region list (pass empty string to use provider default)
    #[arg(long, value_delimiter = ',')]
    regions: Option<Vec<String>>,
}

#[derive(Args, Debug)]
struct CloudAccountTestArgs {
    /// Saved account name or id (omit when testing unsaved fields; when
    /// combined with overrides, its stored secret is reused if omitted)
    reference: Option<String>,
    /// Provider for an unsaved test: aliyun | huawei | tencent
    #[arg(long)]
    provider: Option<String>,
    /// AccessKey ID / SecretId for an unsaved test
    #[arg(long)]
    access_key_id: Option<String>,
    /// Secret key for an unsaved test (not saved)
    #[arg(long)]
    secret_access_key: Option<String>,
    /// Read the test secret key from stdin
    #[arg(long, conflicts_with = "secret_access_key")]
    secret_access_key_stdin: bool,
    /// Comma-separated regions for the test (optional)
    #[arg(long, value_delimiter = ',')]
    regions: Vec<String>,
}

#[derive(Subcommand, Debug)]
enum RegistryCmd {
    /// Manage registry sources
    Source {
        #[command(subcommand)]
        command: RegistrySourceCmd,
    },
    /// Sync services/instances for one or all registry sources
    Sync {
        /// Source name or id (default: all sources)
        #[arg(long)]
        source: Option<String>,
    },
    /// List synced services with instance counts
    Services {
        /// Filter by source name or id
        #[arg(long)]
        source: Option<String>,
    },
    /// List synced service instances and their linked hosts
    Instances {
        /// Filter by source name or id
        #[arg(long)]
        source: Option<String>,
    },
    /// List synced configuration items (Nacos config center)
    Configs {
        /// Filter by source name or id
        #[arg(long)]
        source: Option<String>,
        /// Filter by namespace
        #[arg(long)]
        namespace: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum RegistrySourceCmd {
    /// Add a registry connection (namespaces/groups are discovered on sync; password is stored encrypted)
    Add {
        /// Unique source name
        #[arg(long)]
        name: String,
        /// Registry provider (default: nacos)
        #[arg(long, default_value = "nacos")]
        provider: String,
        /// Server URL, e.g. http://127.0.0.1:8848 (a trailing /nacos is stripped)
        #[arg(long)]
        server_url: String,
        /// Optional username for Nacos auth
        #[arg(long)]
        username: Option<String>,
        /// Password for Nacos auth (stored encrypted)
        #[arg(long)]
        password: Option<String>,
        /// Read the password from stdin
        #[arg(long, conflicts_with = "password")]
        password_stdin: bool,
    },
    /// Update a registry connection (omitted fields stay; --username "" clears auth)
    Edit(RegistrySourceEditArgs),
    /// List registry sources
    List,
    /// Remove a registry source (also deletes synced instances and secret)
    Remove {
        /// Source name or id
        reference: String,
    },
    /// Test registry connectivity (saved source, or unsaved parameters)
    Test(RegistrySourceTestArgs),
}

#[derive(Args, Debug)]
struct RegistrySourceEditArgs {
    /// Source name or id
    reference: String,
    /// New unique source name
    #[arg(long)]
    name: Option<String>,
    /// New provider (default: nacos)
    #[arg(long)]
    provider: Option<String>,
    /// New server URL (trailing /nacos is stripped)
    #[arg(long)]
    server_url: Option<String>,
    /// New username (empty string clears auth and the stored password)
    #[arg(long)]
    username: Option<String>,
    /// New password (stored encrypted; omit to keep the current one)
    #[arg(long)]
    password: Option<String>,
    /// Read the new password from stdin
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
}

#[derive(Args, Debug)]
struct RegistrySourceTestArgs {
    /// Saved source name or id (omit when testing unsaved fields; when
    /// combined with overrides, its stored password is reused if omitted)
    reference: Option<String>,
    /// Provider for an unsaved test (default: nacos)
    #[arg(long)]
    provider: Option<String>,
    /// Server URL for an unsaved test
    #[arg(long)]
    server_url: Option<String>,
    /// Username for an unsaved test (empty string = no auth)
    #[arg(long)]
    username: Option<String>,
    /// Password for an unsaved test (not saved)
    #[arg(long)]
    password: Option<String>,
    /// Read the test password from stdin
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
}

#[derive(Subcommand, Debug)]
enum JenkinsCmd {
    /// Manage configured Jenkins servers (token stored in the encrypted vault)
    Server {
        #[command(subcommand)]
        command: JenkinsServerCmd,
    },
    /// Fetch jobs and their last build status into the local cache
    Sync {
        /// Server name or id (default: all configured servers)
        #[arg(long)]
        server: Option<String>,
    },
    /// List synced jobs (service/environment are parsed from `<service>-<env>`)
    Jobs {
        /// Filter by environment suffix (dev, test, prod, hw-prod, ...)
        #[arg(long)]
        env: Option<String>,
        /// Filter by service prefix (gateway, oatuh, pms-device, ...)
        #[arg(long)]
        service: Option<String>,
        /// Substring match on job name
        #[arg(long)]
        search: Option<String>,
    },
    /// Show recent builds of a job (live from Jenkins, includes parameters/changes/commit)
    Builds {
        /// Job name (e.g. gateway-dev)
        job: String,
        /// Max builds to return (default 10, max 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Resolve the last successful build and its git commit
    LastSuccess {
        /// Job name (e.g. gateway-dev)
        #[arg(long)]
        job: Option<String>,
        /// Service prefix (used with --env instead of --job)
        #[arg(long)]
        service: Option<String>,
        /// Environment suffix (used with --service instead of --job)
        #[arg(long)]
        env: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum JenkinsServerCmd {
    /// Add or configure a Jenkins server
    Add {
        /// Server name (unique, default: default)
        #[arg(long, default_value = "default")]
        name: String,
        /// Jenkins base URL, e.g. https://jenkins.example.com
        #[arg(long)]
        url: String,
        /// Jenkins username
        #[arg(long)]
        username: String,
        /// API token (prefer --token-stdin to keep it out of argv)
        #[arg(long)]
        token: Option<String>,
        /// Read the API token from stdin
        #[arg(long, conflicts_with = "token")]
        token_stdin: bool,
        /// Skip TLS certificate verification (self-signed Jenkins)
        #[arg(long)]
        insecure: bool,
    },
    /// List configured Jenkins servers (tokens are never shown)
    List,
    /// Remove a Jenkins server, its synced jobs and stored token
    Remove {
        /// Server name or id
        server: String,
    },
    /// Test connectivity and credentials for a Jenkins server
    Test {
        /// Server name or id
        server: String,
    },
}

#[derive(Subcommand, Debug)]
enum GitCmd {
    /// Manage local git repositories under the registered paths
    Repo {
        #[command(subcommand)]
        command: GitRepoCmd,
    },
    /// Show live branch/HEAD/dirty status for one or all repositories
    Status {
        /// Repo name (omit for all repositories)
        #[arg(long)]
        repo: Option<String>,
    },
    /// Fetch remote branches/tags for one or all repositories (never moves HEAD)
    Fetch {
        /// Repo name (omit for all repositories)
        #[arg(long)]
        repo: Option<String>,
    },
    /// Show recent commits of a repository
    Log {
        /// Repo name
        #[arg(long)]
        repo: String,
        /// Max commits (default 10, max 100)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Switch a repository to a commit or to an environment's last successful release.
    /// High risk: goes through operation policy + human approval.
    Switch {
        /// Repo name
        #[arg(long)]
        repo: String,
        /// Commit SHA or git ref to check out (mutually exclusive with --env)
        #[arg(long, conflicts_with = "env")]
        rev: Option<String>,
        /// Environment name; uses the Jenkins job `<service>-<env>` last successful build commit
        #[arg(long)]
        env: Option<String>,
        /// Discard tracked uncommitted changes before switching (requires its own approval)
        #[arg(long)]
        discard: bool,
        /// Resolve and report the target commit without switching
        #[arg(long)]
        dry_run: bool,
        /// Approval id returned by a previous confirmation_required result
        #[arg(long, value_name = "ID")]
        approval: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum GitRepoCmd {
    /// Register an existing local git repository
    Add {
        /// Repo name (unique)
        #[arg(long)]
        name: String,
        /// Local repository path (e.g. D:\workspace\xchd_web)
        #[arg(long)]
        path: String,
        /// Jenkins service prefix to match jobs (default: repo name)
        #[arg(long)]
        service: Option<String>,
        /// Git remote name (default: origin)
        #[arg(long)]
        remote: Option<String>,
    },
    /// List registered repositories
    List,
    /// Unregister a repository (does not delete its files)
    Remove {
        /// Repo name
        name: String,
    },
}

#[derive(Subcommand, Debug)]
enum ArchitectureCmd {
    /// Print the unified architecture graph (nodes + edges) as JSON
    Graph,
    /// Collect current runtime metrics (cloud monitor + SSH) and live traffic
    Runtime,
}

#[derive(Subcommand, Debug)]
enum AlertCmd {
    /// Manage notification channels (webhook / feishu)
    Channel {
        #[command(subcommand)]
        command: AlertChannelCmd,
    },
    /// Manage alert rules (event types, channels, cooldown)
    Rule {
        #[command(subcommand)]
        command: AlertRuleCmd,
    },
    /// Send a test alert (through rules; or directly to a channel with --channel)
    Test {
        /// Send directly to this channel name/id (bypasses rules and cooldown)
        #[arg(long)]
        channel: Option<String>,
        /// Message text
        #[arg(long)]
        message: Option<String>,
    },
    /// Show alert history
    History {
        /// Max records (default 100, max 1000)
        #[arg(long)]
        limit: Option<u32>,
    },
}

#[derive(Subcommand, Debug)]
enum AlertChannelCmd {
    /// Add a notification channel (secret is stored encrypted in the vault)
    Add {
        /// Unique channel name
        #[arg(long)]
        name: String,
        /// Channel kind: webhook | feishu
        #[arg(long)]
        kind: String,
        /// Target URL
        #[arg(long)]
        url: String,
        /// Optional signing secret (stored encrypted)
        #[arg(long)]
        secret: Option<String>,
        /// Read the signing secret from stdin
        #[arg(long, conflicts_with = "secret")]
        secret_stdin: bool,
    },
    /// List notification channels
    List,
    /// Remove a notification channel (also deletes its secret)
    Remove {
        /// Channel name or id
        reference: String,
    },
}

#[derive(Subcommand, Debug)]
enum AlertRuleCmd {
    /// Add an alert rule
    Add {
        /// Unique rule name
        #[arg(long)]
        name: String,
        /// Comma-separated event types (empty = all): policy_denied, host_key_error,
        /// host_connection_failed, cloud_instances_changed, registry_health_changed, test
        #[arg(long, value_delimiter = ',')]
        event_types: Vec<String>,
        /// Comma-separated channel names or ids (empty = all channels)
        #[arg(long, value_delimiter = ',')]
        channels: Vec<String>,
        /// Dedup cooldown in seconds per (rule, dedup_key) (default 300)
        #[arg(long)]
        cooldown: Option<u64>,
        /// Create the rule disabled
        #[arg(long)]
        disabled: bool,
    },
    /// List alert rules
    List,
    /// Remove an alert rule
    Remove {
        /// Rule name or id
        reference: String,
    },
}

#[derive(Args, Debug)]
struct HostAddArgs {
    /// Unique host name
    #[arg(long)]
    name: String,
    /// Host address (IP or hostname)
    #[arg(long)]
    address: String,
    /// SSH port
    #[arg(long, default_value_t = 22)]
    port: u16,
    /// SSH username
    #[arg(long)]
    username: String,
    /// Password (stored encrypted in the vault)
    #[arg(long)]
    password: Option<String>,
    /// Read the password from stdin (safer than --password; keeps secrets out of argv)
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
    /// Path to a private key file
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key
    #[arg(long)]
    passphrase: Option<String>,
    /// Read the private-key passphrase from stdin
    #[arg(long, conflicts_with = "passphrase")]
    passphrase_stdin: bool,
    /// Comma-separated tags
    #[arg(long, value_delimiter = ',')]
    tags: Vec<String>,
}

#[derive(Args, Debug)]
struct HostEditArgs {
    /// Host id or name
    host: String,
    /// New unique host name
    #[arg(long)]
    name: Option<String>,
    /// New host address (IP or hostname)
    #[arg(long)]
    address: Option<String>,
    /// New SSH port
    #[arg(long)]
    port: Option<u16>,
    /// New SSH username
    #[arg(long)]
    username: Option<String>,
    /// Switch to password auth and store this password encrypted in the vault
    #[arg(long)]
    password: Option<String>,
    /// Read the new password from stdin
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
    /// Switch to private-key auth using this key file
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key (set/update; empty string clears it)
    #[arg(long)]
    passphrase: Option<String>,
    /// Read the new passphrase from stdin
    #[arg(long, conflicts_with = "passphrase")]
    passphrase_stdin: bool,
    /// Replace tags (comma-separated; pass an empty string to clear)
    #[arg(long, value_delimiter = ',')]
    tags: Option<Vec<String>>,
}

#[derive(Args, Debug)]
struct HostTestArgs {
    /// Host id or name (omit when testing unsaved parameters with --address;
    /// when combined with --address, its stored credential is reused if no new credential is given)
    #[arg(required_unless_present = "address")]
    host: Option<String>,
    /// Test unsaved connection parameters: host address (IP or hostname)
    #[arg(long)]
    address: Option<String>,
    /// SSH port for --address (default 22)
    #[arg(long)]
    port: Option<u16>,
    /// SSH username for --address
    #[arg(long)]
    username: Option<String>,
    /// Password to test (not saved)
    #[arg(long)]
    password: Option<String>,
    /// Read the test password from stdin
    #[arg(long, conflicts_with = "password")]
    password_stdin: bool,
    /// Private key file to test (not saved)
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key (not saved)
    #[arg(long)]
    passphrase: Option<String>,
    /// Read the test passphrase from stdin
    #[arg(long, conflicts_with = "passphrase")]
    passphrase_stdin: bool,
}

#[derive(Args, Debug)]
struct ExecArgs {
    /// Host id or name
    #[arg(long)]
    host: String,
    /// Command to execute
    #[arg(long)]
    cmd: String,
    /// Approval id from a prior `confirmation_required` after a human approved it
    #[arg(long, value_name = "ID")]
    approval: Option<String>,
    /// Remote command timeout in seconds (default 120; 0 = no limit)
    #[arg(long, default_value_t = 120)]
    timeout: u64,
    /// Truncate stdout/stderr in --json output beyond this many bytes (default 262144; 0 = no limit)
    #[arg(long, default_value_t = 262144)]
    max_output_bytes: usize,
    /// Evaluate policy and print the decision without executing
    #[arg(long)]
    dry_run: bool,
}

#[derive(Subcommand, Debug)]
enum PolicyCmd {
    /// Check a command against the policy without executing it
    Check {
        /// Command to check
        #[arg(long)]
        cmd: String,
        /// Host id or name used for host-scoped rules
        #[arg(long)]
        host: Option<String>,
    },
    /// List all active policy rules
    List,
}

#[derive(Subcommand, Debug)]
enum VaultCmd {
    /// Store a secret
    Set {
        /// Secret key
        key: String,
        /// Secret value
        value: Option<String>,
        /// Read the secret value from stdin
        #[arg(long, conflicts_with = "value")]
        value_stdin: bool,
    },
    /// Read a secret
    Get {
        /// Secret key
        key: String,
    },
    /// Delete a secret
    Delete {
        /// Secret key
        key: String,
    },
    /// List secret keys (values are never listed)
    List,
}

struct CliFailure {
    code: &'static str,
    exit: i32,
    message: String,
    hint: Option<String>,
    retryable: bool,
    details: Option<Value>,
}

impl CliFailure {
    fn new(code: &'static str, exit: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            exit,
            message: message.into(),
            hint: None,
            retryable: false,
            details: None,
        }
    }

    fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    fn with_retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl From<AppError> for CliFailure {
    fn from(err: AppError) -> Self {
        match err {
            AppError::PolicyDenied { rule_id, reason } => {
                let message = format!("denied by policy ({rule_id}): {reason}");
                Self::new("policy_denied", EXIT_POLICY_DENIED, message)
                    .with_hint(format!(
                        "命令被策略规则 {rule_id} 拒绝：{reason}。如实告知用户，禁止改写命令、拆分命令或换写法绕过策略。"
                    ))
                    .with_details(json!({ "rule_id": rule_id, "reason": reason }))
            }
            AppError::ConfirmationRequired {
                rule_id,
                reason,
                target,
                command,
                approval_id,
            } => {
                let id_text = approval_id
                    .clone()
                    .unwrap_or_else(|| "<approval-id>".to_string());
                let message = format!("confirmation required ({rule_id}): {reason}");
                let hint = format!(
                    "此操作需要人工确认。把 error.details 原样告诉用户：请用户在 Mediterranean 桌面端确认，或在交互终端执行 `mediterranean approval approve {id_text}`；批准后用同一条命令加 `--approval {id_text}` 重试。不要改写命令、不要重试原命令、不要尝试绕过审批。"
                );
                let mut details = json!({
                    "target": target,
                    "host": target,
                    "command": command,
                    "rule_id": rule_id,
                    "reason": reason,
                    "expires_in_seconds": application::APPROVAL_TTL_SECONDS,
                });
                if let Some(id) = approval_id {
                    details["approval_id"] = json!(id);
                }
                Self::new("confirmation_required", EXIT_NEEDS_CONFIRMATION, message)
                    .with_hint(hint)
                    .with_details(details)
            }
            AppError::ConfirmationDenied { rule_id, reason } => {
                let message = format!("confirmation denied ({rule_id}): {reason}");
                Self::new("confirmation_denied", EXIT_NEEDS_CONFIRMATION, message)
                    .with_hint("用户已拒绝该操作；不要重试或改写命令，向用户确认下一步。")
                    .with_details(json!({ "rule_id": rule_id, "reason": reason }))
            }
            AppError::ApprovalInvalid(message) => Self::new(
                "approval_invalid",
                EXIT_NEEDS_CONFIRMATION,
                format!("approval is invalid: {message}"),
            )
            .with_hint(
                "审批无效：可能已过期（5 分钟）、已被使用，或与主机/命令/规则不匹配。请重新执行原命令获取新的 approval_id 并请用户批准。",
            ),
            AppError::Timeout(message) => Self::new(
                "timeout",
                EXIT_ERROR,
                format!("command timed out: {message}"),
            )
            .with_hint("远程命令超时；可用 --timeout <秒> 调大（0 表示不限制），或改用更快/分页的查询。")
            .with_retryable(true),
            AppError::InvalidInput(message) => Self::new(
                "invalid_input",
                EXIT_INVALID_INPUT,
                format!("invalid input: {message}"),
            )
            .with_hint("核对参数：`mediterranean manifest` 或 `mediterranean guide <topic>`；可先用 --dry-run 预演。"),
            AppError::NotFound(message) => Self::new("not_found", EXIT_ERROR, format!("not found: {message}"))
                .with_hint("先运行 `mediterranean --json context` 或 `mediterranean --json host list` 核对名称/ID。"),
            AppError::HostKey(message) => Self::new(
                "host_key_error",
                EXIT_ERROR,
                format!("host key error: {message}"),
            )
            .with_hint("主机指纹未知或不匹配。不要自行修改 known_hosts：请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <host>` 确认指纹后再重试。"),
            AppError::Storage(message) => {
                Self::new("storage_error", EXIT_ERROR, format!("storage error: {message}"))
            }
            AppError::Vault(message) => {
                Self::new("vault_error", EXIT_ERROR, format!("vault error: {message}"))
            }
            AppError::Ssh(message) => Self::new("ssh_error", EXIT_ERROR, format!("ssh error: {message}"))
                .with_hint("SSH 连接或执行失败：确认主机可达、用户名与认证配置正确，可运行 `mediterranean host test <host>` 诊断。")
                .with_retryable(true),
            AppError::Internal(message) => {
                Self::new("internal_error", EXIT_ERROR, format!("internal error: {message}"))
            }
            AppError::Cloud(message) => {
                Self::new("cloud_error", EXIT_ERROR, format!("cloud error: {message}"))
                    .with_hint("云 API 调用失败：核对云账号/区域配置与网络，可用 `cloud account test` 诊断。")
                    .with_retryable(true)
            }
            AppError::Notify(message) => {
                Self::new("notify_error", EXIT_ERROR, format!("notify error: {message}"))
                    .with_hint("通知发送失败：检查渠道 URL、密钥与网络。")
                    .with_retryable(true)
            }
            AppError::Git(message) => Self::new("git_error", EXIT_ERROR, format!("git error: {message}"))
                .with_hint("Git 操作失败：确认仓库路径存在、是 git 仓库且远程可访问；可用 `mediterranean --json git status --repo <name>` 诊断。工作区有未提交修改时需显式 `--discard` 并获人工批准。"),
            AppError::Jenkins(message) => Self::new(
                "jenkins_error",
                EXIT_ERROR,
                format!("jenkins error: {message}"),
            )
            .with_hint("Jenkins 请求失败：核对服务器地址、用户名/API Token、TLS 与网络；可用 `mediterranean --json jenkins server test <name>` 诊断。")
            .with_retryable(true),
        }
    }
}

struct CliConfirmer;

#[async_trait]
impl Confirmer for CliConfirmer {
    async fn confirm(&self, request: &ConfirmRequest) -> Result<ConfirmOutcome, PortError> {
        if !std::io::stdin().is_terminal() {
            return Ok(ConfirmOutcome::Unavailable);
        }
        println!();
        println!("[confirm] host:    {}", request.host_name);
        println!("[confirm] command: {}", request.command);
        println!("[confirm] rule:    {} - {}", request.rule_id, request.reason);
        print!("允许执行吗? [y/N]: ");
        let _ = std::io::stdout().flush();

        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_err() {
            return Ok(ConfirmOutcome::Unavailable);
        }
        let answer = line.trim().to_ascii_lowercase();
        if answer == "y" || answer == "yes" {
            Ok(ConfirmOutcome::Approved)
        } else {
            Ok(ConfirmOutcome::Denied)
        }
    }
}

struct CliApprover;

#[async_trait]
impl HostKeyApprover for CliApprover {
    async fn approve_new_key(
        &self,
        host: &str,
        port: u16,
        fingerprint: &str,
    ) -> Result<bool, PortError> {
        if !std::io::stdin().is_terminal() {
            return Err(PortError::HostKey(format!(
                "unknown host key {fingerprint} for {host}:{port}; run in an interactive terminal to trust it"
            )));
        }
        println!();
        println!("[host key] {host}:{port} presents an unknown key fingerprint:");
        println!("  {fingerprint}");
        print!("信任并保存该指纹? [y/N]: ");
        let _ = std::io::stdout().flush();

        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_err() {
            return Ok(false);
        }
        let answer = line.trim().to_ascii_lowercase();
        Ok(answer == "y" || answer == "yes")
    }
}

fn meta(started: Instant) -> Value {
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "elapsed_ms": started.elapsed().as_millis() as u64,
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
}

fn envelope_ok<T: Serialize>(data: T, started: Instant) -> Value {
    json!({
        "ok": true,
        "data": data,
        "error": Value::Null,
        "meta": meta(started),
    })
}

fn envelope_err(failure: &CliFailure, started: Instant) -> Value {
    let mut error = json!({
        "code": failure.code,
        "message": failure.message,
        "retryable": failure.retryable,
    });
    if let Some(hint) = &failure.hint {
        error["hint"] = json!(hint);
    }
    if let Some(details) = &failure.details {
        error["details"] = details.clone();
    }
    json!({
        "ok": false,
        "data": Value::Null,
        "error": error,
        "meta": meta(started),
    })
}

/// Read a secret from stdin, stripping only trailing CR/LF (preserves spaces).
fn read_stdin_trimmed() -> Result<String, CliFailure> {
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, format!("read stdin: {e}")))?;
    Ok(buf.trim_end_matches(['\r', '\n']).to_string())
}

fn stdin_secret(flag: bool) -> Result<Option<String>, CliFailure> {
    if flag {
        Ok(Some(read_stdin_trimmed()?))
    } else {
        Ok(None)
    }
}

fn pick_secret(
    literal: Option<String>,
    stdin_flag: bool,
) -> Result<Option<String>, CliFailure> {
    match stdin_secret(stdin_flag)? {
        Some(value) => Ok(Some(value)),
        None => Ok(literal),
    }
}

fn truncate_output(text: &str, max_bytes: usize) -> (String, bool, usize) {
    let total = text.len();
    if max_bytes == 0 || total <= max_bytes {
        return (text.to_string(), false, total);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true, total)
}

fn emit<T: Serialize>(
    json_mode: bool,
    data: T,
    started: Instant,
    human: impl FnOnce(&T),
) -> Result<(), CliFailure> {
    if json_mode {
        let text = serde_json::to_string_pretty(&envelope_ok(&data, started))
            .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
        println!("{text}");
    } else {
        human(&data);
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let started = Instant::now();
    let json_mode = cli.json;
    let code = match run(cli, started).await {
        Ok(()) => EXIT_OK,
        Err(failure) => {
            if json_mode {
                let text = serde_json::to_string_pretty(&envelope_err(&failure, started))
                    .unwrap_or_else(|_| {
                        format!(
                            "{{\"ok\":false,\"error\":{{\"code\":\"{}\",\"message\":\"{}\"}}}}",
                            failure.code,
                            failure.message.replace('"', "'")
                        )
                    });
                println!("{text}");
            } else {
                eprintln!("error[{}]: {}", failure.code, failure.message);
                if let Some(hint) = &failure.hint {
                    eprintln!("hint: {hint}");
                }
            }
            failure.exit
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli, started: Instant) -> Result<(), CliFailure> {
    let json_mode = cli.json;
    let data_dir = cli.data_dir.clone();
    match cli.command {
        Commands::Manifest => {
            let manifest = manifest::build_manifest();
            let text = serde_json::to_string_pretty(&manifest)
                .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
            println!("{text}");
            Ok(())
        }
        Commands::Guide { topic } => handle_guide(topic, json_mode, started),
        Commands::Agent { command } => handle_agent(command, json_mode, started),
        command => {
            let app = bootstrap::build_app(
                data_dir.clone(),
                Arc::new(CliConfirmer),
                Arc::new(CliApprover),
            )
            .await
            .map_err(|e| CliFailure::new("bootstrap_error", EXIT_ERROR, e.to_string()))?;
            run_with_app(app, command, data_dir, json_mode, started).await
        }
    }
}

async fn run_with_app(
    app: Arc<application::App>,
    command: Commands,
    data_dir: Option<PathBuf>,
    json_mode: bool,
    started: Instant,
) -> Result<(), CliFailure> {
    match command {
        Commands::Manifest | Commands::Guide { .. } | Commands::Agent { .. } => {
            unreachable!("handled before app bootstrap")
        }
        Commands::Host { command } => match command {
            HostCmd::Add(args) => {
                let password = pick_secret(args.password, args.password_stdin)?;
                let passphrase = pick_secret(args.passphrase, args.passphrase_stdin)?;
                let host = app
                    .add_host(application::NewHost {
                        name: args.name,
                        address: args.address,
                        port: args.port,
                        username: args.username,
                        password,
                        identity_file: args
                            .identity_file
                            .map(|p| p.to_string_lossy().into_owned()),
                        passphrase,
                        tags: args.tags,
                    })
                    .await?;
                emit(json_mode, &host, started, |host| {
                    println!(
                        "added host '{}' ({}) {}@{}:{}",
                        host.name, host.id, host.username, host.address, host.port
                    );
                })?
            }
            HostCmd::Edit(args) => {
                let password = pick_secret(args.password, args.password_stdin)?;
                let passphrase = pick_secret(args.passphrase, args.passphrase_stdin)?;
                let host = app
                    .update_host(
                        &args.host,
                        application::HostUpdate {
                            name: args.name,
                            address: args.address,
                            port: args.port,
                            username: args.username,
                            password,
                            identity_file: args
                                .identity_file
                                .map(|p| p.to_string_lossy().into_owned()),
                            passphrase,
                            tags: args.tags,
                        },
                    )
                    .await?;
                emit(json_mode, &host, started, |host| {
                    println!(
                        "updated host '{}' ({}) {}@{}:{}",
                        host.name, host.id, host.username, host.address, host.port
                    );
                })?
            }
            HostCmd::List => {
                let hosts = app.list_hosts().await?;
                emit(
                    json_mode,
                    json!({ "hosts": &hosts }),
                    started,
                    |_| {
                        if hosts.is_empty() {
                            println!("no hosts registered");
                        }
                        for host in &hosts {
                            println!(
                                "{}  {}@{}:{}  [{}]  {}{}",
                                host.name,
                                host.username,
                                host.address,
                                host.port,
                                host.id,
                                host.tags.join(","),
                                if host.is_cloud_managed() {
                                    "  [cloud-managed]"
                                } else {
                                    ""
                                }
                            );
                        }
                    },
                )?
            }
            HostCmd::Remove { host } => {
                let removed = app.remove_host(&host).await?;
                emit(json_mode, &removed, started, |removed| {
                    println!("removed host '{}' ({})", removed.name, removed.id);
                })?
            }
            HostCmd::Test(args) => {
                let password = pick_secret(args.password, args.password_stdin)?;
                let passphrase = pick_secret(args.passphrase, args.passphrase_stdin)?;
                if let Some(address) = args.address {
                    let fingerprint = app
                        .test_connection_draft(application::TestHostInput {
                            existing_id: args.host.clone(),
                            address: address.clone(),
                            port: args.port.unwrap_or(22),
                            username: args.username.unwrap_or_default(),
                            password,
                            identity_file: args
                                .identity_file
                                .map(|p| p.to_string_lossy().into_owned()),
                            passphrase,
                        })
                        .await?;
                    emit(
                        json_mode,
                        json!({
                            "host": args.host.unwrap_or_else(|| address.clone()),
                            "address": address,
                            "fingerprint": fingerprint,
                            "trusted": true,
                            "saved": false,
                        }),
                        started,
                        |_| println!("connection OK, host key {fingerprint}"),
                    )?
                } else {
                    let host = args.host.ok_or_else(|| {
                        CliFailure::new(
                            "invalid_input",
                            EXIT_INVALID_INPUT,
                            "host id/name or --address is required",
                        )
                    })?;
                    let fingerprint = app.test_connection(&host).await?;
                    emit(
                        json_mode,
                        json!({
                            "host": host,
                            "fingerprint": fingerprint,
                            "trusted": true,
                            "saved": true,
                        }),
                        started,
                        |_| println!("connection OK, host key {fingerprint}"),
                    )?
                }
            }
            HostCmd::Import { file } => {
                let summary = app
                    .import_ssh_config(file.map(|p| p.to_string_lossy().into_owned()))
                    .await?;
                emit(json_mode, &summary, started, |summary| {
                    println!(
                        "imported from {}: {} entries, {} added, {} skipped",
                        summary.path,
                        summary.total_entries,
                        summary.added.len(),
                        summary.skipped.len()
                    );
                    for name in &summary.added {
                        println!("  + {name}");
                    }
                    for skip in &summary.skipped {
                        println!("  - {}: {}", skip.name, skip.reason);
                    }
                })?
            }
        },
        Commands::Exec(args) => {
            if args.dry_run {
                let host = app.resolve_host(&args.host).await?;
                let input = PolicyCheckInput {
                    command: args.cmd.clone(),
                    host_name: Some(host.name.clone()),
                    host_tags: host.tags.clone(),
                };
                let decision = app.check_policy(&input);
                let requires_approval = matches!(decision, PolicyDecision::RequireConfirm { .. });
                emit(
                    json_mode,
                    json!({
                        "host": host.name,
                        "command": args.cmd,
                        "decision": decision,
                        "would_execute": matches!(decision, PolicyDecision::Allow),
                        "requires_approval": requires_approval,
                    }),
                    started,
                    |value| {
                        println!(
                            "host: {}\ndecision: {}\nwould_execute: {}",
                            value["host"], value["decision"], value["would_execute"]
                        );
                    },
                )?
            } else {
                let options = ExecOptions {
                    approval_id: args.approval,
                    timeout: if args.timeout == 0 {
                        None
                    } else {
                        Some(Duration::from_secs(args.timeout))
                    },
                    actor: Some("cli".to_string()),
                };
                let output = app
                    .exec_command_with_options(&args.host, None, &args.cmd, options)
                    .await?;
                let (stdout, stdout_truncated, stdout_total_bytes) =
                    truncate_output(&output.stdout, args.max_output_bytes);
                let (stderr, stderr_truncated, stderr_total_bytes) =
                    truncate_output(&output.stderr, args.max_output_bytes);
                let value = json!({
                    "host": args.host,
                    "stdout": stdout,
                    "stdout_truncated": stdout_truncated,
                    "stdout_total_bytes": stdout_total_bytes,
                    "stderr": stderr,
                    "stderr_truncated": stderr_truncated,
                    "stderr_total_bytes": stderr_total_bytes,
                    "exit_code": output.exit_code,
                });
                if json_mode {
                    emit(json_mode, value, started, |_| {})?;
                } else {
                    print!("{}", output.stdout);
                    if !output.stderr.is_empty() {
                        eprint!("{}", output.stderr);
                    }
                    if output.exit_code != 0 {
                        eprintln!("[remote exit code: {}]", output.exit_code);
                    }
                }
            }
        }
        Commands::Jenkins { command } => match command {
            JenkinsCmd::Server { command } => match command {
                JenkinsServerCmd::Add {
                    name,
                    url,
                    username,
                    token,
                    token_stdin,
                    insecure,
                } => {
                    let token = pick_secret(token, token_stdin)?.ok_or_else(|| {
                        CliFailure::new(
                            "invalid_input",
                            EXIT_INVALID_INPUT,
                            "jenkins API token is required (use --token-stdin)",
                        )
                        .with_hint("推荐：echo $TOKEN | mediterranean --json jenkins server add --url <url> --username <user> --token-stdin")
                    })?;
                    let server = app
                        .add_jenkins_server(application::NewJenkinsServer {
                            name,
                            url,
                            username,
                            token,
                            verify_tls: !insecure,
                        })
                        .await?;
                    emit(json_mode, &server, started, |server| {
                        println!(
                            "added jenkins server '{}' url={} username={} id={}",
                            server.name, server.url, server.username, server.id
                        );
                    })?
                }
                JenkinsServerCmd::List => {
                    let servers = app.list_jenkins_servers().await?;
                    emit(
                        json_mode,
                        json!({ "servers": &servers }),
                        started,
                        |_| {
                            if servers.is_empty() {
                                println!("no jenkins servers configured");
                            }
                            for server in &servers {
                                println!(
                                    "{}  {}  user={}  verify_tls={}  id={}",
                                    server.name,
                                    server.url,
                                    server.username,
                                    server.verify_tls,
                                    server.id
                                );
                            }
                        },
                    )?
                }
                JenkinsServerCmd::Remove { server } => {
                    let removed = app.remove_jenkins_server(&server).await?;
                    emit(
                        json_mode,
                        json!({ "removed": &removed }),
                        started,
                        |_| println!("removed jenkins server '{}'", removed.name),
                    )?
                }
                JenkinsServerCmd::Test { server } => {
                    let result = app.test_jenkins_server(&server).await?;
                    emit(
                        json_mode,
                        json!({ "server": server, "result": result }),
                        started,
                        |_| println!("jenkins ok: {result}"),
                    )?
                }
            },
            JenkinsCmd::Sync { server } => {
                let result = app.sync_jenkins(server.as_deref()).await?;
                emit(json_mode, &result, started, |result| {
                    for server in &result.servers {
                        println!(
                            "synced server '{}': {} jobs",
                            server.server_name, server.jobs
                        );
                    }
                    println!("total jobs: {}", result.total_jobs);
                })?
            }
            JenkinsCmd::Jobs {
                env,
                service,
                search,
            } => {
                let jobs = app
                    .list_jenkins_jobs(env.as_deref(), service.as_deref(), search.as_deref())
                    .await?;
                emit(
                    json_mode,
                    json!({ "jobs": &jobs }),
                    started,
                    |_| {
                        if jobs.is_empty() {
                            println!("no synced jobs (run `mediterranean jenkins sync` first)");
                        }
                        for job in &jobs {
                            println!(
                                "{:<28} env={:<8} last={} success={} failure={}",
                                job.name,
                                if job.environment.is_empty() { "-" } else { &job.environment },
                                job.last_build_number
                                    .map(|n| format!("#{n}{}", job.last_build_result.as_deref().map(|r| format!("({r})")).unwrap_or_default()))
                                    .unwrap_or_else(|| "-".to_string()),
                                job.last_success_number
                                    .map(|n| format!("#{n}"))
                                    .unwrap_or_else(|| "-".to_string()),
                                job.last_failure_number
                                    .map(|n| format!("#{n}"))
                                    .unwrap_or_else(|| "-".to_string()),
                            );
                        }
                    },
                )?
            }
            JenkinsCmd::Builds { job, limit } => {
                let builds = app.jenkins_builds(&job, limit).await?;
                emit(
                    json_mode,
                    json!({ "job": job, "builds": &builds }),
                    started,
                    |_| {
                        if builds.is_empty() {
                            println!("no builds for job '{job}'");
                        }
                        for build in &builds {
                            println!(
                                "#{} {} commit={} branch={} by={}",
                                build.number,
                                build.result.as_deref().unwrap_or(if build.building { "BUILDING" } else { "UNKNOWN" }),
                                build.commit_sha.as_deref().map(|s| &s[..s.len().min(10)]).unwrap_or("-"),
                                build.branch.as_deref().unwrap_or("-"),
                                build.triggered_by.as_deref().unwrap_or("-"),
                            );
                        }
                    },
                )?
            }
            JenkinsCmd::LastSuccess { job, service, env } => {
                let result = if let Some(job) = job {
                    app.jenkins_last_success(&job).await?
                } else {
                    let service = service.ok_or_else(|| {
                        CliFailure::new(
                            "invalid_input",
                            EXIT_INVALID_INPUT,
                            "--job or both --service and --env are required",
                        )
                    })?;
                    let env = env.ok_or_else(|| {
                        CliFailure::new(
                            "invalid_input",
                            EXIT_INVALID_INPUT,
                            "--job or both --service and --env are required",
                        )
                    })?;
                    app.resolve_last_success(&service, &env).await?
                };
                emit(json_mode, &result, started, |result| {
                    println!(
                        "job {} #{} result={} commit={}",
                        result.job.name,
                        result.build.number,
                        result.build.result.as_deref().unwrap_or("-"),
                        result.commit_sha
                    );
                })?
            }
        },
        Commands::Git { command } => match command {
            GitCmd::Repo { command } => match command {
                GitRepoCmd::Add {
                    name,
                    path,
                    service,
                    remote,
                } => {
                    let repo = app
                        .add_git_repo(application::NewGitRepo {
                            name,
                            path,
                            service,
                            remote,
                        })
                        .await?;
                    emit(json_mode, &repo, started, |repo| {
                        println!(
                            "registered git repo '{}' path={} service={} remote={}",
                            repo.name, repo.path, repo.service, repo.remote
                        );
                    })?
                }
                GitRepoCmd::List => {
                    let repos = app.list_git_repos().await?;
                    emit(
                        json_mode,
                        json!({ "repos": &repos }),
                        started,
                        |_| {
                            if repos.is_empty() {
                                println!("no git repos registered");
                            }
                            for repo in &repos {
                                println!(
                                    "{}  {}  service={}  remote={}",
                                    repo.name, repo.path, repo.service, repo.remote
                                );
                            }
                        },
                    )?
                }
                GitRepoCmd::Remove { name } => {
                    let removed = app.remove_git_repo(&name).await?;
                    emit(
                        json_mode,
                        json!({ "removed": &removed }),
                        started,
                        |_| println!("unregistered git repo '{}'", removed.name),
                    )?
                }
            },
            GitCmd::Status { repo } => {
                if let Some(reference) = repo {
                    let view = app.git_repo_status(&reference).await?;
                    emit(json_mode, &view, started, |view| {
                        println!(
                            "{}  path={}  branch={} head={} dirty={} untracked={}",
                            view.repo.name,
                            view.repo.path,
                            view.status.as_ref().and_then(|s| s.branch.clone()).unwrap_or_else(|| "(detached)".into()),
                            view.status.as_ref().and_then(|s| s.head.as_deref()).map(|s| &s[..s.len().min(10)]).unwrap_or("-"),
                            view.status.as_ref().map(|s| s.dirty).unwrap_or(false),
                            view.status.as_ref().map(|s| s.untracked).unwrap_or(false),
                        );
                        if let Some(err) = &view.error {
                            println!("  error: {err}");
                        }
                    })?
                } else {
                    let views = app.list_git_repos_with_status().await?;
                    emit(
                        json_mode,
                        json!({ "repos": &views }),
                        started,
                        |_| {
                            if views.is_empty() {
                                println!("no git repos registered");
                            }
                            for view in &views {
                                match &view.status {
                                    Some(status) => println!(
                                        "{}  branch={} head={} dirty={} changes={}",
                                        view.repo.name,
                                        status.branch.as_deref().unwrap_or("(detached)"),
                                        status.head.as_deref().map(|s| &s[..s.len().min(10)]).unwrap_or("-"),
                                        status.dirty,
                                        status.changes.len()
                                    ),
                                    None => println!(
                                        "{}  error={}",
                                        view.repo.name,
                                        view.error.as_deref().unwrap_or("unknown")
                                    ),
                                }
                            }
                        },
                    )?
                }
            }
            GitCmd::Fetch { repo } => {
                let reports = app
                    .fetch_git_repos(
                        repo.as_deref(),
                        false,
                        &application::OperationOptions::cli(None),
                    )
                    .await?;
                let failures: Vec<&application::GitFetchReport> =
                    reports.iter().filter(|report| !report.ok).collect();
                if !failures.is_empty() {
                    let summary = failures
                        .iter()
                        .map(|report| {
                            format!(
                                "{}: {}",
                                report.repo_name,
                                report.error.as_deref().unwrap_or("fetch failed")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                    return Err(CliFailure::new(
                        "git_error",
                        EXIT_ERROR,
                        format!("git fetch failed: {summary}"),
                    )
                    .with_hint("检查远程地址、网络与凭据（使用系统 git 配置）；可运行 `mediterranean --json git status --repo <name>` 诊断。")
                    .with_retryable(true)
                    .with_details(json!({ "reports": &reports })));
                }
                emit(
                    json_mode,
                    json!({ "reports": &reports }),
                    started,
                    |_| {
                        for report in &reports {
                            println!(
                                "{}  fetched={} head={} {}",
                                report.repo_name,
                                report.ok,
                                report.head_after.as_deref().map(|s| &s[..s.len().min(10)]).unwrap_or("-"),
                                report.note
                            );
                        }
                    },
                )?
            }
            GitCmd::Log { repo, limit } => {
                let commits = app.git_repo_log(&repo, limit).await?;
                emit(
                    json_mode,
                    json!({ "repo": repo, "commits": &commits }),
                    started,
                    |_| {
                        for commit in &commits {
                            println!(
                                "{}  {}  {}  {}",
                                commit.short_hash, commit.author, commit.subject, commit.timestamp_ms
                            );
                        }
                    },
                )?
            }
            GitCmd::Switch {
                repo,
                rev,
                env,
                discard,
                dry_run,
                approval,
            } => {
                let opts = application::OperationOptions::cli(approval);
                let result = app
                    .switch_git_repo(
                        &repo,
                        application::GitSwitchRequest {
                            rev,
                            env,
                            discard,
                            dry_run,
                        },
                        &opts,
                    )
                    .await?;
                emit(json_mode, &result, started, |result| {
                    println!(
                        "{}: {} -> {} ({}{}){}{}",
                        result.repo_name,
                        result.previous_head.as_deref().map(|s| &s[..s.len().min(10)]).unwrap_or("-"),
                        &result.new_head[..result.new_head.len().min(10)],
                        result.source,
                        result
                            .job_name
                            .as_ref()
                            .map(|job| format!(" {job} #{}", result.build_number.unwrap_or(0)))
                            .unwrap_or_default(),
                        if result.detached { " [detached]" } else { "" },
                        if result.dry_run { " [dry-run]" } else { "" }
                    );
                })?
            }
        },
        Commands::Policy { command } => match command {
            PolicyCmd::Check { cmd, host } => {
                let (host_name, host_tags) = match &host {
                    Some(reference) => match app.resolve_host(reference).await {
                        Ok(host) => (Some(host.name), host.tags),
                        Err(_) => (Some(reference.clone()), Vec::new()),
                    },
                    None => (None, Vec::new()),
                };
                let input = PolicyCheckInput {
                    command: cmd,
                    host_name,
                    host_tags,
                };
                let decision = app.check_policy(&input);
                emit(
                    json_mode,
                    json!({ "input": &input, "decision": &decision }),
                    started,
                    |_| match &decision {
                        PolicyDecision::Allow => println!("decision: allow"),
                        PolicyDecision::Deny { rule_id, reason } => {
                            println!("decision: deny (rule: {rule_id}) - {reason}");
                        }
                        PolicyDecision::RequireConfirm { rule_id, reason } => {
                            println!("decision: require_confirm (rule: {rule_id}) - {reason}");
                        }
                    },
                )?
            }
            PolicyCmd::List => {
                let rules = app.policy_rules();
                let operation_rules = app.policy_operation_rules();
                emit(
                    json_mode,
                    json!({ "rules": &rules, "operation_rules": &operation_rules }),
                    started,
                    |_| {
                        for rule in &rules {
                            let effect = match rule.effect {
                                domain::PolicyEffect::Deny => "deny",
                                domain::PolicyEffect::RequireConfirm => "require_confirm",
                            };
                            println!("[{effect}] {} - {}", rule.id, rule.description);
                        }
                        for rule in &operation_rules {
                            let effect = match rule.effect {
                                domain::PolicyEffect::Deny => "deny",
                                domain::PolicyEffect::RequireConfirm => "require_confirm",
                            };
                            println!(
                                "[{effect}] ({}) {} - {}",
                                rule.operation, rule.id, rule.description
                            );
                        }
                    },
                )?
            }
        },
        Commands::Vault { command } => match command {
            VaultCmd::Set {
                key,
                value,
                value_stdin,
            } => {
                let value = match pick_secret(value, value_stdin)? {
                    Some(value) => value,
                    None => {
                        return Err(CliFailure::new(
                            "invalid_input",
                            EXIT_INVALID_INPUT,
                            "secret value is required (pass VALUE or use --value-stdin)",
                        ));
                    }
                };
                app.vault_set(&key, &value).await?;
                emit(
                    json_mode,
                    json!({ "key": key, "stored": true }),
                    started,
                    |_| println!("secret '{key}' stored"),
                )?
            }
            VaultCmd::Get { key } => {
                let value = app.vault_get(&key).await?.ok_or_else(|| {
                    CliFailure::new("not_found", EXIT_ERROR, format!("secret '{key}' not found"))
                })?;
                emit(
                    json_mode,
                    json!({ "key": key, "value": value }),
                    started,
                    |_| println!("{value}"),
                )?
            }
            VaultCmd::Delete { key } => {
                let removed = app.vault_delete(&key).await?;
                emit(
                    json_mode,
                    json!({ "key": key, "removed": removed }),
                    started,
                    |_| {
                        if removed {
                            println!("secret '{key}' deleted");
                        } else {
                            println!("secret '{key}' not found");
                        }
                    },
                )?
            }
            VaultCmd::List => {
                let keys = app.vault_list().await?;
                emit(
                    json_mode,
                    json!({ "keys": &keys }),
                    started,
                    |_| {
                        if keys.is_empty() {
                            println!("vault is empty");
                        }
                        for key in &keys {
                            println!("{key}");
                        }
                    },
                )?
            }
        },
        Commands::KnownHosts { command } => match command {
            KnownHostsCmd::List => {
                let known = app.list_known_hosts().await?;
                emit(
                    json_mode,
                    json!({ "known_hosts": &known }),
                    started,
                    |_| {
                        if known.is_empty() {
                            println!("no trusted host keys");
                        }
                        for item in &known {
                            println!(
                                "{}:{}  {}  {}",
                                item.host,
                                item.port,
                                item.fingerprint,
                                item.updated_at.to_rfc3339()
                            );
                        }
                    },
                )?
            }
            KnownHostsCmd::Remove { host, port } => {
                let removed = app.remove_known_host(&host, port).await?;
                emit(
                    json_mode,
                    json!({ "host": host, "port": port, "removed": removed }),
                    started,
                    |_| {
                        if removed {
                            println!("removed trusted host key {host}:{port}");
                        } else {
                            println!("host key {host}:{port} not found");
                        }
                    },
                )?
            }
        },
        Commands::Module { command } => match command {
            ModuleCmd::List => {
                let modules = app.list_modules();
                emit(
                    json_mode,
                    json!({ "modules": &modules }),
                    started,
                    |_| {
                        for module in &modules {
                            println!("{} [{}] - {}", module.name, module.risk, module.description);
                            for param in &module.params {
                                println!(
                                    "    --{} ({}{}) {}",
                                    param.name,
                                    if param.required { "required" } else { "optional" },
                                    match &param.default {
                                        Some(d) => format!(", default={d}"),
                                        None => String::new(),
                                    },
                                    param.description
                                );
                            }
                        }
                    },
                )?
            }
            ModuleCmd::Run {
                name,
                host,
                params,
                approval,
                timeout,
            } => {
                let parsed: Value = serde_json::from_str(&params).map_err(|e| {
                    CliFailure::new(
                        "invalid_input",
                        EXIT_INVALID_INPUT,
                        format!("invalid --params JSON: {e}"),
                    )
                })?;
                if !parsed.is_object() && !parsed.is_null() {
                    return Err(CliFailure::new(
                        "invalid_input",
                        EXIT_INVALID_INPUT,
                        "--params must be a JSON object",
                    ));
                }
                let options = ExecOptions {
                    approval_id: approval,
                    timeout: if timeout == 0 {
                        None
                    } else {
                        Some(Duration::from_secs(timeout))
                    },
                    actor: Some("cli".to_string()),
                };
                let result = app
                    .run_module_with_options(&host, None, &name, parsed, options)
                    .await?;
                emit(json_mode, result, started, |result| {
                    println!("{}", serde_json::to_string_pretty(result).unwrap_or_default());
                })?
            }
        },
        Commands::Cloud { command } => match command {
            CloudCmd::Account { command } => match command {
                CloudAccountCmd::Add {
                    name,
                    provider,
                    access_key_id,
                    secret_access_key,
                    secret_access_key_stdin,
                    regions,
                } => {
                    let secret_access_key = pick_secret(secret_access_key, secret_access_key_stdin)?
                        .ok_or_else(|| {
                            CliFailure::new(
                                "invalid_input",
                                EXIT_INVALID_INPUT,
                                "--secret-access-key or --secret-access-key-stdin is required",
                            )
                        })?;
                    let account = app
                        .add_cloud_account(application::NewCloudAccount {
                            name,
                            provider,
                            access_key_id,
                            secret_access_key,
                            regions,
                        })
                        .await?;
                    emit(json_mode, &account, started, |account| {
                        println!(
                            "added cloud account '{}' provider={} ak={} id={} regions={}",
                            account.name,
                            account.provider,
                            account.access_key_id,
                            account.id,
                            if account.regions.is_empty() {
                                "(provider default)".to_string()
                            } else {
                                account.regions.join(",")
                            }
                        );
                    })?
                }
                CloudAccountCmd::Edit(args) => {
                    let secret_access_key =
                        pick_secret(args.secret_access_key, args.secret_access_key_stdin)?;
                    let account = app
                        .update_cloud_account(
                            &args.reference,
                            application::CloudAccountUpdate {
                                name: args.name,
                                provider: args.provider,
                                access_key_id: args.access_key_id,
                                secret_access_key,
                                regions: args.regions,
                            },
                        )
                        .await?;
                    emit(json_mode, &account, started, |account| {
                        println!(
                            "updated cloud account '{}' provider={} ak={} id={} regions={}",
                            account.name,
                            account.provider,
                            account.access_key_id,
                            account.id,
                            if account.regions.is_empty() {
                                "(provider default)".to_string()
                            } else {
                                account.regions.join(",")
                            }
                        );
                    })?
                }
                CloudAccountCmd::List => {
                    let accounts = app.list_cloud_accounts().await?;
                    emit(
                        json_mode,
                        json!({ "accounts": &accounts }),
                        started,
                        |_| {
                            if accounts.is_empty() {
                                println!("no cloud accounts configured");
                            }
                            for account in &accounts {
                                println!(
                                    "{}  provider={}  ak={}  id={}  regions={}",
                                    account.name,
                                    account.provider,
                                    account.access_key_id,
                                    account.id,
                                    account.regions.join(",")
                                );
                            }
                        },
                    )?
                }
                CloudAccountCmd::Remove { reference } => {
                    let removed = app.remove_cloud_account(&reference).await?;
                    emit(json_mode, &removed, started, |account| {
                        println!("removed cloud account '{}' ({})", account.name, account.id);
                    })?
                }
                CloudAccountCmd::Test(args) => {
                    let secret_access_key =
                        pick_secret(args.secret_access_key, args.secret_access_key_stdin)?;
                    let saved = args.reference.is_some()
                        && args.provider.is_none()
                        && args.access_key_id.is_none()
                        && secret_access_key.is_none()
                        && args.regions.is_empty();
                    let message = if saved {
                        let reference = args.reference.clone().unwrap_or_default();
                        app.test_cloud_account(&reference).await?
                    } else if let Some(reference) = args.reference.clone() {
                        let existing = app.resolve_cloud_account(&reference).await?;
                        let provider = args.provider.unwrap_or(existing.provider);
                        let access_key_id = args
                            .access_key_id
                            .unwrap_or(existing.access_key_id);
                        let regions = if args.regions.is_empty() {
                            existing.regions
                        } else {
                            args.regions
                        };
                        app.test_cloud_account_draft(application::TestCloudAccountInput {
                            existing_id: Some(reference),
                            provider,
                            access_key_id,
                            secret_access_key: secret_access_key.clone(),
                            regions,
                        })
                        .await?
                    } else {
                        let provider = args.provider.ok_or_else(|| {
                            CliFailure::new(
                                "invalid_input",
                                EXIT_INVALID_INPUT,
                                "--provider is required when testing without a saved account",
                            )
                        })?;
                        let access_key_id = args.access_key_id.ok_or_else(|| {
                            CliFailure::new(
                                "invalid_input",
                                EXIT_INVALID_INPUT,
                                "--access-key-id is required when testing without a saved account",
                            )
                        })?;
                        app.test_cloud_account_draft(application::TestCloudAccountInput {
                            existing_id: None,
                            provider,
                            access_key_id,
                            secret_access_key,
                            regions: args.regions,
                        })
                        .await?
                    };
                    emit(
                        json_mode,
                        json!({ "message": message, "saved": saved }),
                        started,
                        |_| println!("{message}"),
                    )?
                }
            },
            CloudCmd::Sync { account, period } => {
                let results = app
                    .sync_cloud(account.as_deref(), period.as_deref())
                    .await?;
                emit(
                    json_mode,
                    json!({ "results": &results }),
                    started,
                    |_| {
                        if results.is_empty() {
                            println!("no cloud accounts configured");
                        }
                        for result in &results {
                            println!(
                                "{} [{}]: {} instances, {} linked to hosts",
                                result.account_name,
                                result.provider,
                                result.instance_count,
                                result.linked_count
                            );
                            if let Some(cost) = &result.cost {
                                println!(
                                    "  cost {}: {} {}",
                                    cost.period, cost.total, cost.currency
                                );
                            }
                            if let Some(err) = &result.cost_error {
                                println!("  cost error: {err}");
                            }
                        }
                    },
                )?
            }
            CloudCmd::Instances { account } => {
                let instances = app.list_cloud_instances(account.as_deref()).await?;
                emit(
                    json_mode,
                    json!({ "instances": &instances }),
                    started,
                    |_| {
                        if instances.is_empty() {
                            println!("no synced instances (run `cloud sync` first)");
                        }
                        for item in &instances {
                            let link = match (&item.linked_host_name, &item.link_reason) {
                                (Some(name), Some(reason)) => format!(" -> host {name} ({reason})"),
                                _ => " (unlinked)".to_string(),
                            };
                            println!(
                                "{} [{}] {} {} pub={} priv={}{}",
                                item.instance.name,
                                item.instance.provider,
                                item.instance.status,
                                item.instance.region,
                                item.instance.public_ip.as_deref().unwrap_or("-"),
                                item.instance.private_ip.as_deref().unwrap_or("-"),
                                link
                            );
                        }
                    },
                )?
            }
            CloudCmd::Cost {
                account,
                period,
                refresh,
            } => {
                let record = app
                    .get_cloud_cost(&account, &period, refresh)
                    .await?;
                emit(json_mode, &record, started, |record| {
                    println!(
                        "{} {} total={} {} (fetched {})",
                        record.provider,
                        record.period,
                        record.total,
                        record.currency,
                        record.fetched_at.to_rfc3339()
                    );
                    for item in &record.by_product {
                        println!("  {}: {:.2}", item.product, item.amount);
                    }
                })?
            }
        },
        Commands::Registry { command } => match command {
            RegistryCmd::Source { command } => match command {
                RegistrySourceCmd::Add {
                    name,
                    provider,
                    server_url,
                    username,
                    password,
                    password_stdin,
                } => {
                    let password = pick_secret(password, password_stdin)?;
                    let source = app
                        .add_registry_source(application::NewRegistrySource {
                            name,
                            provider,
                            server_url,
                            username,
                            password,
                        })
                        .await?;
                    emit(json_mode, &source, started, |source| {
                        println!(
                            "added registry source '{}' provider={} url={} auth={} id={}",
                            source.name,
                            source.provider,
                            source.server_url,
                            source.username.as_deref().unwrap_or("none"),
                            source.id
                        );
                    })?
                }
                RegistrySourceCmd::Edit(args) => {
                    let password = pick_secret(args.password, args.password_stdin)?;
                    let source = app
                        .update_registry_source(
                            &args.reference,
                            application::RegistrySourceUpdate {
                                name: args.name,
                                provider: args.provider,
                                server_url: args.server_url,
                                username: args.username,
                                password,
                            },
                        )
                        .await?;
                    emit(json_mode, &source, started, |source| {
                        println!(
                            "updated registry source '{}' provider={} url={} auth={} id={}",
                            source.name,
                            source.provider,
                            source.server_url,
                            source.username.as_deref().unwrap_or("none"),
                            source.id
                        );
                    })?
                }
                RegistrySourceCmd::List => {
                    let sources = app.list_registry_sources().await?;
                    emit(
                        json_mode,
                        json!({ "sources": &sources }),
                        started,
                        |_| {
                            if sources.is_empty() {
                                println!("no registry sources configured");
                            }
                            for source in &sources {
                                println!(
                                    "{}  provider={}  url={}  auth={}  id={}",
                                    source.name,
                                    source.provider,
                                    source.server_url,
                                    source.username.as_deref().unwrap_or("none"),
                                    source.id
                                );
                            }
                        },
                    )?
                }
                RegistrySourceCmd::Remove { reference } => {
                    let removed = app.remove_registry_source(&reference).await?;
                    emit(json_mode, &removed, started, |source| {
                        println!("removed registry source '{}' ({})", source.name, source.id);
                    })?
                }
                RegistrySourceCmd::Test(args) => {
                    let password = pick_secret(args.password, args.password_stdin)?;
                    let saved = args.reference.is_some()
                        && args.provider.is_none()
                        && args.server_url.is_none()
                        && args.username.is_none()
                        && password.is_none();
                    let message = if saved {
                        let reference = args.reference.clone().unwrap_or_default();
                        app.test_registry_source(&reference).await?
                    } else if let Some(reference) = args.reference.clone() {
                        let existing = app.resolve_registry_source(&reference).await?;
                        let provider = args.provider.unwrap_or(existing.provider);
                        let server_url = args.server_url.unwrap_or(existing.server_url);
                        app.test_registry_source_draft(application::TestRegistrySourceInput {
                            existing_id: Some(reference),
                            provider,
                            server_url,
                            username: args.username,
                            password: password.clone(),
                        })
                        .await?
                    } else {
                        let server_url = args.server_url.ok_or_else(|| {
                            CliFailure::new(
                                "invalid_input",
                                EXIT_INVALID_INPUT,
                                "--server-url is required when testing without a saved source",
                            )
                        })?;
                        app.test_registry_source_draft(application::TestRegistrySourceInput {
                            existing_id: None,
                            provider: args
                                .provider
                                .unwrap_or_else(|| "nacos".to_string()),
                            server_url,
                            username: args.username,
                            password,
                        })
                        .await?
                    };
                    emit(
                        json_mode,
                        json!({ "message": message, "saved": saved }),
                        started,
                        |_| println!("{message}"),
                    )?
                }
            },
            RegistryCmd::Sync { source } => {
                let results = app.sync_registry(source.as_deref()).await?;
                emit(
                    json_mode,
                    json!({ "results": &results }),
                    started,
                    |_| {
                        if results.is_empty() {
                            println!("no registry sources configured");
                        }
                        for result in &results {
                            println!(
                                "{} [{}]: {} services, {} instances ({} healthy), {} configs, namespaces={}",
                                result.source_name,
                                result.provider,
                                result.service_count,
                                result.instance_count,
                                result.healthy_count,
                                result.config_count,
                                if result.namespaces.is_empty() {
                                    "-".to_string()
                                } else {
                                    result.namespaces.join(",")
                                }
                            );
                        }
                    },
                )?
            }
            RegistryCmd::Services { source } => {
                let services = app.list_registry_services(source.as_deref()).await?;
                emit(
                    json_mode,
                    json!({ "services": &services }),
                    started,
                    |_| {
                        if services.is_empty() {
                            println!("no synced services (run `registry sync` first)");
                        }
                        for svc in &services {
                            println!(
                                "{} / {} / {} ({}): {}/{} healthy",
                                svc.registry_name,
                                svc.namespace,
                                svc.service,
                                svc.group,
                                svc.healthy_count,
                                svc.instance_count
                            );
                        }
                    },
                )?
            }
            RegistryCmd::Instances { source } => {
                let instances = app.list_registry_instances(source.as_deref()).await?;
                emit(
                    json_mode,
                    json!({ "instances": &instances }),
                    started,
                    |_| {
                        if instances.is_empty() {
                            println!("no synced service instances (run `registry sync` first)");
                        }
                        for item in &instances {
                            let link = match (&item.linked_host_name, &item.link_reason) {
                                (Some(name), Some(reason)) => format!(" -> host {name} ({reason})"),
                                _ => " (unlinked)".to_string(),
                            };
                            println!(
                                "{}:{} {} [{}]{} healthy={} enabled={} cluster={}",
                                item.instance.ip,
                                item.instance.port,
                                item.instance.service,
                                item.instance.group,
                                link,
                                item.instance.healthy,
                                item.instance.enabled,
                                item.instance.cluster
                            );
                        }
                    },
                )?
            }
            RegistryCmd::Configs { source, namespace } => {
                let configs = app
                    .list_registry_configs(source.as_deref(), namespace.as_deref())
                    .await?;
                emit(
                    json_mode,
                    json!({ "configs": &configs }),
                    started,
                    |_| {
                        if configs.is_empty() {
                            println!("no synced configs (run `registry sync` first)");
                        }
                        for config in &configs {
                            println!(
                                "{} / {} / {} [{}] {} bytes (fetched {})",
                                config.namespace,
                                config.group,
                                config.data_id,
                                config.config_type,
                                config.content.len(),
                                config.fetched_at.to_rfc3339()
                            );
                        }
                    },
                )?
            }
        },
        Commands::Architecture { command } => match command {
            ArchitectureCmd::Graph => {
                let graph = app.get_architecture_graph().await?;
                emit(json_mode, &graph, started, |graph| {
                    let mut counts = std::collections::BTreeMap::new();
                    for node in &graph.nodes {
                        *counts.entry(node.kind.as_str()).or_insert(0usize) += 1;
                    }
                    println!(
                        "architecture graph: {} nodes, {} edges",
                        graph.nodes.len(),
                        graph.edges.len()
                    );
                    for (kind, count) in counts {
                        println!("  {kind}: {count}");
                    }
                })?
            }
            ArchitectureCmd::Runtime => {
                let runtime = app.get_architecture_runtime().await?;
                emit(
                    json_mode,
                    &runtime,
                    started,
                    |runtime| {
                        println!(
                            "architecture runtime: {} metric samples, {} traffic flows, {} warnings",
                            runtime.metrics.len(),
                            runtime.traffic.len(),
                            runtime.warnings.len()
                        );
                        for warning in &runtime.warnings {
                            println!("  warning: {warning}");
                        }
                    },
                )?
            }
        },
        Commands::Alert { command } => match command {
            AlertCmd::Channel { command } => match command {
                AlertChannelCmd::Add {
                    name,
                    kind,
                    url,
                    secret,
                    secret_stdin,
                } => {
                    let secret = pick_secret(secret, secret_stdin)?;
                    let channel = app
                        .add_notification_channel(application::NewChannel {
                            name,
                            kind,
                            url,
                            secret,
                        })
                        .await?;
                    emit(json_mode, &channel, started, |channel| {
                        println!(
                            "added channel '{}' kind={} url={} has_secret={} id={}",
                            channel.name,
                            channel.kind,
                            channel.url,
                            channel.has_secret,
                            channel.id
                        );
                    })?
                }
                AlertChannelCmd::List => {
                    let channels = app.list_notification_channels().await?;
                    emit(
                        json_mode,
                        json!({ "channels": &channels }),
                        started,
                        |_| {
                            if channels.is_empty() {
                                println!("no notification channels configured");
                            }
                            for channel in &channels {
                                println!(
                                    "{}  kind={}  has_secret={}  url={}  id={}",
                                    channel.name,
                                    channel.kind,
                                    channel.has_secret,
                                    channel.url,
                                    channel.id
                                );
                            }
                        },
                    )?
                }
                AlertChannelCmd::Remove { reference } => {
                    let removed = app.remove_notification_channel(&reference).await?;
                    emit(json_mode, &removed, started, |channel| {
                        println!("removed channel '{}' ({})", channel.name, channel.id);
                    })?
                }
            },
            AlertCmd::Rule { command } => match command {
                AlertRuleCmd::Add {
                    name,
                    event_types,
                    channels,
                    cooldown,
                    disabled,
                } => {
                    let rule = app
                        .add_alert_rule(application::NewAlertRule {
                            name,
                            event_types,
                            channel_ids: channels,
                            cooldown_seconds: cooldown,
                            enabled: if disabled { Some(false) } else { None },
                        })
                        .await?;
                    emit(json_mode, &rule, started, |rule| {
                        println!(
                            "added rule '{}' events=[{}] channels={} cooldown={}s enabled={} id={}",
                            rule.name,
                            if rule.event_types.is_empty() {
                                "*".to_string()
                            } else {
                                rule.event_types.join(",")
                            },
                            if rule.channel_ids.is_empty() {
                                "all".to_string()
                            } else {
                                rule.channel_ids.len().to_string()
                            },
                            rule.cooldown_seconds,
                            rule.enabled,
                            rule.id
                        );
                    })?
                }
                AlertRuleCmd::List => {
                    let rules = app.list_alert_rules().await?;
                    emit(
                        json_mode,
                        json!({ "rules": &rules }),
                        started,
                        |_| {
                            if rules.is_empty() {
                                println!("no alert rules configured");
                            }
                            for rule in &rules {
                                println!(
                                    "{}  events=[{}]  channels={}  cooldown={}s  enabled={}  id={}",
                                    rule.name,
                                    if rule.event_types.is_empty() {
                                        "*".to_string()
                                    } else {
                                        rule.event_types.join(",")
                                    },
                                    rule.channel_ids.len(),
                                    rule.cooldown_seconds,
                                    rule.enabled,
                                    rule.id
                                );
                            }
                        },
                    )?
                }
                AlertRuleCmd::Remove { reference } => {
                    let removed = app.remove_alert_rule(&reference).await?;
                    emit(json_mode, &removed, started, |rule| {
                        println!("removed rule '{}' ({})", rule.name, rule.id);
                    })?
                }
            },
            AlertCmd::Test { channel, message } => {
                if let Some(channel) = channel {
                    let record = app
                        .test_notification_channel(&channel, message.as_deref())
                        .await?;
                    emit(json_mode, &record, started, |record| {
                        println!("channel test: {}", record.title);
                        for delivery in &record.deliveries {
                            println!(
                                "  {} [{}] ok={} {}",
                                delivery.channel_name,
                                delivery.kind,
                                delivery.ok,
                                delivery.error.as_deref().unwrap_or("")
                            );
                        }
                    })?
                } else {
                    let result = app.send_test_alert(message.as_deref()).await?;
                    emit(json_mode, &result, started, |result| {
                        println!(
                            "test alert: matched_rules={} suppressed={} alerts={}",
                            result.matched_rules,
                            result.suppressed,
                            result.alerts.len()
                        );
                        for alert in &result.alerts {
                            for delivery in &alert.deliveries {
                                println!(
                                    "  {} [{}] ok={} {}",
                                    delivery.channel_name,
                                    delivery.kind,
                                    delivery.ok,
                                    delivery.error.as_deref().unwrap_or("")
                                );
                            }
                        }
                    })?
                }
            }
            AlertCmd::History { limit } => {
                let alerts = app.list_alerts(limit).await?;
                emit(
                    json_mode,
                    json!({ "alerts": &alerts }),
                    started,
                    |_| {
                        if alerts.is_empty() {
                            println!("no alerts yet");
                        }
                        for alert in &alerts {
                            let deliveries = alert
                                .deliveries
                                .iter()
                                .map(|d| format!("{}:{}", d.channel_name, if d.ok { "ok" } else { "fail" }))
                                .collect::<Vec<_>>()
                                .join(", ");
                            println!(
                                "{} [{}] {} - {} ({})",
                                alert.created_at.to_rfc3339(),
                                alert.severity,
                                alert.event_type,
                                alert.title,
                                deliveries
                            );
                        }
                    },
                )?
            }
        },
        Commands::Context => {
            let hosts = app.list_hosts().await?;
            let cloud_accounts = app.list_cloud_accounts().await?;
            let registry_sources = app.list_registry_sources().await?;
            let alert_rules = app.list_alert_rules().await?;
            let pending = app.pending_approvals().await?;
            let rules = app.policy_rules();
            let operation_rules = app.policy_operation_rules();
            let jenkins_servers = app.list_jenkins_servers().await?;
            let jenkins_jobs = app.list_jenkins_jobs(None, None, None).await?;
            let git_repos = app.list_git_repos().await?;
            let agent = agent::user_status();
            let resolved_data_dir = data_dir
                .clone()
                .or_else(|| bootstrap::default_data_dir().ok())
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let host_items: Vec<Value> = hosts
                .iter()
                .map(|host| {
                    json!({
                        "id": host.id,
                        "name": host.name,
                        "address": host.address,
                        "port": host.port,
                        "username": host.username,
                        "tags": host.tags,
                        "managed_by": host.managed_by,
                    })
                })
                .collect();
            let pending_items: Vec<Value> = pending
                .iter()
                .map(|item| {
                    json!({
                        "id": item.id,
                        "kind": item.kind,
                        "target": item.target,
                        "rule_id": item.rule_id,
                        "reason": item.reason,
                        "created_at": item.created_at,
                        "expires_at": item.expires_at,
                    })
                })
                .collect();
            let context = json!({
                "version": env!("CARGO_PKG_VERSION"),
                "agent_doc_version": agent::AGENT_DOC_VERSION,
                "data_dir": resolved_data_dir.clone(),
                "hosts": host_items,
                "counts": {
                    "hosts": hosts.len(),
                    "cloud_accounts": cloud_accounts.len(),
                    "registry_sources": registry_sources.len(),
                    "alert_rules": alert_rules.len(),
                    "policy_rules": rules.len(),
                    "operation_rules": operation_rules.len(),
                    "pending_approvals": pending.len(),
                    "jenkins_servers": jenkins_servers.len(),
                    "jenkins_jobs": jenkins_jobs.len(),
                    "git_repos": git_repos.len(),
                },
                "jenkins_servers": jenkins_servers
                    .iter()
                    .map(|server| json!({ "id": server.id, "name": server.name, "url": server.url }))
                    .collect::<Vec<_>>(),
                "git_repos": git_repos
                    .iter()
                    .map(|repo| json!({ "name": repo.name, "path": repo.path, "service": repo.service, "remote": repo.remote }))
                    .collect::<Vec<_>>(),
                "pending_approvals": pending_items,
                "agent": agent,
                "notes": [
                    "Credentials are never included in this response.",
                    "Use `mediterranean manifest` and `mediterranean guide <topic>` for command details."
                ],
            });
            emit(json_mode, &context, started, |ctx| {
                println!(
                    "Mediterranean CLI v{} (agent doc v{})  data_dir: {}",
                    env!("CARGO_PKG_VERSION"),
                    agent::AGENT_DOC_VERSION,
                    resolved_data_dir
                );
                println!(
                    "hosts: {}  cloud_accounts: {}  registry_sources: {}  alert_rules: {}  jenkins_jobs: {}  git_repos: {}  pending_approvals: {}",
                    hosts.len(),
                    cloud_accounts.len(),
                    registry_sources.len(),
                    alert_rules.len(),
                    jenkins_jobs.len(),
                    git_repos.len(),
                    pending.len()
                );
                for host in &hosts {
                    println!(
                        "  {}  {}@{}:{}  [{}]{}",
                        host.name,
                        host.username,
                        host.address,
                        host.port,
                        host.tags.join(","),
                        if host.is_cloud_managed() { "  [cloud-managed]" } else { "" }
                    );
                }
                let _ = ctx;
            })?
        }
        Commands::Approval { command } => match command {
            ApprovalCmd::List { pending, limit } => {
                let approvals = app.list_approvals(pending, limit).await?;
                emit(
                    json_mode,
                    json!({ "approvals": &approvals }),
                    started,
                    |_| {
                        if approvals.is_empty() {
                            println!("no approval requests");
                        }
                        for item in &approvals {
                            let expires = chrono::DateTime::from_timestamp_millis(item.expires_at)
                                .map(|t| t.to_rfc3339())
                                .unwrap_or_default();
                            println!(
                                "{}  [{}]  {}  rule={}  expires={}\n  command: {}",
                                item.id, item.status, item.target, item.rule_id, expires, item.command
                            );
                        }
                    },
                )?
            }
            ApprovalCmd::Approve { id } => {
                decide_approval_interactive(&app, &id, true, json_mode, started).await?
            }
            ApprovalCmd::Deny { id } => {
                decide_approval_interactive(&app, &id, false, json_mode, started).await?
            }
        },
        Commands::Activity { command } => match command {
            ActivityCmd::List { limit } => {
                let records = app.list_activity(limit).await?;
                emit(
                    json_mode,
                    json!({ "activity": &records }),
                    started,
                    |_| {
                        if records.is_empty() {
                            println!("no activity yet");
                        }
                        for record in &records {
                            let ts = chrono::DateTime::from_timestamp_millis(record.ts)
                                .map(|t| t.to_rfc3339())
                                .unwrap_or_default();
                            println!(
                                "{}  [{}]  {}  {}  {}  exit={}  {}",
                                ts,
                                record.actor,
                                record.kind,
                                record.target,
                                if record.ok { "ok" } else { "fail" },
                                record
                                    .exit_code
                                    .map(|code| code.to_string())
                                    .unwrap_or_else(|| "-".to_string()),
                                record.summary
                            );
                        }
                    },
                )?
            }
        },
    }
    Ok(())
}

fn handle_guide(
    topic: Option<String>,
    json_mode: bool,
    started: Instant,
) -> Result<(), CliFailure> {
    match topic {
        None => {
            let topics: Vec<Value> = guide::topics()
                .iter()
                .map(|item| json!({ "topic": item.name, "summary": item.summary }))
                .collect();
            if json_mode {
                let data = json!({
                    "topics": topics,
                    "version": env!("CARGO_PKG_VERSION"),
                    "agent_doc_version": agent::AGENT_DOC_VERSION,
                });
                let text = serde_json::to_string_pretty(&envelope_ok(&data, started))
                    .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
                println!("{text}");
            } else {
                println!("可用主题（mediterranean guide <topic>）：");
                for item in guide::topics() {
                    println!("  {:<10} {}", item.name, item.summary);
                }
            }
            Ok(())
        }
        Some(topic) => {
            let content = guide::content(&topic).ok_or_else(|| {
                CliFailure::new(
                    "not_found",
                    EXIT_ERROR,
                    format!("unknown guide topic '{topic}'"),
                )
                .with_hint(format!("可用主题：{}", guide::topic_names().join(", ")))
            })?;
            if json_mode {
                let data = json!({
                    "topic": topic,
                    "content": content,
                    "version": env!("CARGO_PKG_VERSION"),
                    "agent_doc_version": agent::AGENT_DOC_VERSION,
                });
                let text = serde_json::to_string_pretty(&envelope_ok(&data, started))
                    .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
                println!("{text}");
            } else {
                print!("{content}");
                if !content.ends_with('\n') {
                    println!();
                }
            }
            Ok(())
        }
    }
}

fn handle_agent(
    command: AgentCmd,
    json_mode: bool,
    started: Instant,
) -> Result<(), CliFailure> {
    match command {
        AgentCmd::Install(args) => {
            let scope = agent::Scope::parse(&args.scope).map_err(|e| {
                CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                    .with_hint("--scope 可选：user, project")
            })?;
            let target = match args.target.as_deref() {
                Some(value) => Some(agent::Target::parse(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                        .with_hint(format!("--target 可选：{}", agent::Target::ALL.join(", ")))
                })?),
                None => None,
            };
            let result = agent::install_cli(
                args.install_dir.as_deref(),
                target,
                scope,
                args.root.as_deref(),
                args.skip_path,
                args.skip_setup,
            )
            .map_err(|e| {
                CliFailure::new("internal_error", EXIT_ERROR, e)
                    .with_hint("确认安装目录可写、没有正在占用 CLI 的进程后重试")
            })?;
            emit(json_mode, &result, started, |result| {
                match result.binary_action.as_str() {
                    "copied" => println!(
                        "installed CLI v{} to {}",
                        result.cli_version, result.installed_path
                    ),
                    "up_to_date" => println!(
                        "CLI v{} already installed at {}",
                        result.cli_version, result.installed_path
                    ),
                    "kept_newer" => println!(
                        "kept newer CLI v{} at {}",
                        result
                            .installed_cli_version
                            .as_deref()
                            .unwrap_or("unknown"),
                        result.installed_path
                    ),
                    _ => println!(
                        "CLI v{} is already running from {}",
                        result.cli_version, result.installed_path
                    ),
                }
                if result.path_updated {
                    println!("added {} to user PATH", result.install_dir);
                } else if result.path_present {
                    println!("{} is already on user PATH", result.install_dir);
                } else {
                    println!("user PATH not updated (--skip-path)");
                }
                match (&result.setup, result.setup_action.as_str()) {
                    (Some(setup), _) => {
                        println!(
                            "agent files: target={}, scope={}, root={}",
                            setup.target, setup.scope, setup.root
                        );
                        for file in &setup.files {
                            println!("  [{}] {}", file.action, file.path);
                        }
                    }
                    (None, "up_to_date") => println!("agent files already up to date"),
                    (None, "skipped") => println!("agent setup skipped"),
                    (None, action) => println!("agent setup: {action}"),
                }
            })?
        }
        AgentCmd::Setup(args) => {
            let scope = agent::Scope::parse(&args.scope).map_err(|e| {
                CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                    .with_hint("--scope 可选：user, project")
            })?;
            let target = match args.target.as_deref() {
                Some(value) => agent::Target::parse(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                        .with_hint(format!("--target 可选：{}", agent::Target::ALL.join(", ")))
                })?,
                None => {
                    let root = agent::resolve_root(scope, args.root.as_deref())
                        .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
                    agent::Target::detect(&root)
                }
            };
            let result = agent::setup(target, scope, args.root.as_deref(), args.dry_run)
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            emit(json_mode, &result, started, |result| {
                println!(
                    "{} agent files (target={}, scope={}, root={}){}",
                    if result.dry_run { "Would write" } else { "Wrote" },
                    result.target,
                    result.scope,
                    result.root,
                    if result.dry_run { " [dry-run]" } else { "" }
                );
                for file in &result.files {
                    println!(
                        "  [{}] {} ({} bytes) - {}",
                        file.action, file.path, file.bytes, file.note
                    );
                }
                if !result.dry_run {
                    println!("state: {}", result.state_path);
                }
            })?
        }
        AgentCmd::Check(args) => {
            let target = match args.target.as_deref() {
                Some(value) => Some(agent::Target::parse(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                })?),
                None => None,
            };
            let scope = agent::Scope::parse(&args.scope).map_err(|e| {
                CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                    .with_hint("--scope 可选：user, project")
            })?;
            let result = agent::check(target, scope, args.root.as_deref())
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            emit(json_mode, &result, started, |result| {
                println!(
                    "installed: {}  stale: {}  cli_changed: {}  cli: {}  agent_doc: {}  on_path: {}",
                    result.installed,
                    result.stale,
                    result.cli_changed,
                    result.cli_version,
                    result.agent_doc_version,
                    result.on_path
                );
                if result.stale {
                    println!("run: {}", result.command);
                }
            })?
        }
        AgentCmd::Print { kind } => {
            let content = agent::print_kind(&kind)
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            if json_mode {
                let data = json!({
                    "kind": kind,
                    "content": content,
                    "version": env!("CARGO_PKG_VERSION"),
                    "agent_doc_version": agent::AGENT_DOC_VERSION,
                });
                let text = serde_json::to_string_pretty(&envelope_ok(&data, started))
                    .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
                println!("{text}");
            } else {
                print!("{content}");
                if !content.ends_with('\n') {
                    println!();
                }
            }
        }
        AgentCmd::Bootstrap => {
            let content = agent::bootstrap_md();
            if json_mode {
                let data = json!({
                    "kind": "bootstrap",
                    "content": content,
                    "version": env!("CARGO_PKG_VERSION"),
                    "agent_doc_version": agent::AGENT_DOC_VERSION,
                });
                let text = serde_json::to_string_pretty(&envelope_ok(&data, started))
                    .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
                println!("{text}");
            } else {
                print!("{content}");
                if !content.ends_with('\n') {
                    println!();
                }
            }
        }
    }
    Ok(())
}

async fn decide_approval_interactive(
    app: &Arc<application::App>,
    id: &str,
    approve: bool,
    json_mode: bool,
    started: Instant,
) -> Result<(), CliFailure> {
    if !std::io::stdin().is_terminal() {
        return Err(CliFailure::new(
            "human_channel_required",
            EXIT_INVALID_INPUT,
            "approval decisions must be made by a human in an interactive terminal (or the desktop app)",
        )
        .with_hint(
            "请用户在交互终端执行该命令，或打开 Mediterranean 桌面端确认待审批请求；AI 不应也无法代替用户批准。",
        ));
    }
    let request = app.get_approval(id).await?.ok_or_else(|| {
        CliFailure::new("not_found", EXIT_ERROR, format!("approval '{id}' not found"))
    })?;
    if request.status != "pending" {
        return Err(CliFailure::new(
            "invalid_input",
            EXIT_INVALID_INPUT,
            format!("approval '{id}' is already {}", request.status),
        )
        .with_hint("该审批已处理或已过期。"));
    }
    let expires = chrono::DateTime::from_timestamp_millis(request.expires_at)
        .map(|t| t.to_rfc3339())
        .unwrap_or_default();
    println!();
    println!("[approval {}]", request.id);
    println!("  kind:    {}", request.kind);
    println!("  target:  {}", request.target);
    println!("  command: {}", request.command);
    println!("  rule:    {} - {}", request.rule_id, request.reason);
    println!("  expires: {expires}");
    print!(
        "{}该操作吗? [y/N]: ",
        if approve { "批准" } else { "拒绝" }
    );
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| {
        CliFailure::new("invalid_input", EXIT_INVALID_INPUT, format!("read stdin: {e}"))
    })?;
    let confirmed = matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes");
    if !confirmed {
        println!("已取消，未做更改。");
        return Ok(());
    }
    let updated = if approve {
        app.approve_approval(id, "tty").await?
    } else {
        app.deny_approval(id, "tty").await?
    };
    emit(json_mode, &updated, started, |request| {
        println!("approval {} is now {}", request.id, request.status);
    })?;
    Ok(())
}

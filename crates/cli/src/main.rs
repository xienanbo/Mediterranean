use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::{AppError, BatchExecOutcome, ExecOptions};
use async_trait::async_trait;
use clap::{Args, Parser, Subcommand};
use domain::{Host, PolicyCheckInput, PolicyDecision};
use ports::{ConfirmOutcome, ConfirmRequest, Confirmer, HostKeyApprover, PortError};
use serde_json::json;

mod agent;
mod guide;
mod manifest;

const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_INVALID_INPUT: i32 = 2;
const EXIT_NEEDS_CONFIRMATION: i32 = 3;
const EXIT_POLICY_DENIED: i32 = 4;
/// SSH-style exit code for native-mode transport/local connection failures.
const EXIT_CONNECTION: i32 = 255;

#[derive(Parser, Debug)]
#[command(
    name = "mediterranean",
    version,
    about = "Mediterranean: AI-callable cross-platform ops workbench"
)]
struct Cli {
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
    /// List configured host names, one per line
    Hosts,
    /// Execute a Linux command on one or more hosts (goes through the policy gate)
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
    /// Target agent(s): claude | cursor | codex | generic (comma list or all; omit to auto-detect all existing clients)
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
    /// Target agent(s): claude | cursor | codex | generic (comma list or all; omit to auto-detect all existing clients)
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
    /// Expected target agent(s) (optional; comma list; defaults to detected clients / installed state)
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
        /// When confirmation is required, wait up to N seconds for a human decision
        /// in the desktop app; omit or 0 to fail immediately with exit code 3
        #[arg(long, value_name = "SECONDS")]
        wait_approval: Option<u64>,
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
    /// Host name/ID, comma-separated hosts, glob pattern (e.g. 'prod-*'), or 'all'
    #[arg(value_name = "TARGET")]
    target: Option<String>,
    /// Linux command to execute (quote shell pipelines as one argument)
    #[arg(value_name = "COMMAND")]
    command: Option<String>,
    /// Host id or name (legacy flag form)
    #[arg(long)]
    host: Option<String>,
    /// Command to execute (legacy flag form)
    #[arg(long)]
    cmd: Option<String>,
    /// Approval id from a prior `confirmation_required` after a human approved it
    #[arg(long, value_name = "ID")]
    approval: Option<String>,
    /// When confirmation is required, wait up to N seconds for a human decision
    /// in the desktop app and execute automatically once approved. Omit or 0
    /// to return immediately with exit code 3 (async retry with --approval).
    #[arg(long, value_name = "SECONDS")]
    wait_approval: Option<u64>,
    /// Remote command timeout in seconds (default 120; 0 = no limit)
    #[arg(long, default_value_t = 120)]
    timeout: u64,
    /// Run under `bash -o pipefail` so pipeline failures propagate (requires bash on the host)
    #[arg(long)]
    pipefail: bool,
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
    /// Plain/native stderr text overriding the default `error[...]` format.
    native_text: Option<String>,
    /// Exit without printing anything (remote command already wrote its output).
    silent: bool,
}

impl CliFailure {
    fn new(code: &'static str, exit: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            exit,
            message: message.into(),
            hint: None,
            native_text: None,
            silent: false,
        }
    }

    fn silent_exit(exit: i32) -> Self {
        Self {
            code: "",
            exit,
            message: String::new(),
            hint: None,
            native_text: None,
            silent: true,
        }
    }

    fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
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
            }
            AppError::PolicyDeniedOnHost { host, rule_id, reason } => {
                let message = format!("denied by policy on {host} ({rule_id}): {reason}");
                Self::new("policy_denied", EXIT_POLICY_DENIED, message)
                    .with_hint(format!(
                        "主机 {host} 上的命令被策略规则 {rule_id} 拒绝：{reason}。如实告知用户，禁止改写命令、拆分命令或换写法绕过策略。"
                    ))
            }
            AppError::ConfirmationRequired {
                rule_id,
                reason,
                approval_id,
                ..
            } => {
                let id_text = approval_id
                    .clone()
                    .unwrap_or_else(|| "<approval-id>".to_string());
                let message = format!("confirmation required ({rule_id}): {reason}");
                let hint = format!(
                    "此操作需要人工确认。把终端输出中的主机、命令与 approval_id 交给用户：请用户在 Mediterranean 桌面端确认，或在交互终端执行 `mediterranean approval approve {id_text}`；批准后用同一条命令加 `--approval {id_text}` 重试。不要改写命令、不要重试原命令、不要尝试绕过审批。"
                );
                Self::new("confirmation_required", EXIT_NEEDS_CONFIRMATION, message)
                    .with_hint(hint)
            }
            AppError::ConfirmationDenied { rule_id, reason } => {
                let message = format!("confirmation denied ({rule_id}): {reason}");
                Self::new("confirmation_denied", EXIT_NEEDS_CONFIRMATION, message)
                    .with_hint("用户已拒绝该操作；不要重试或改写命令，向用户确认下一步。")
            }
            AppError::ApprovalInvalid(message) => Self::new(
                "approval_invalid",
                EXIT_NEEDS_CONFIRMATION,
                format!("approval is invalid: {message}"),
            )
            .with_hint(
                "审批无效：可能已过期（30 分钟）、已被使用，或与主机/命令/规则不匹配。请重新执行原命令获取新的 approval_id 并请用户批准。",
            ),
            AppError::Timeout(message) => Self::new(
                "timeout",
                EXIT_ERROR,
                format!("command timed out: {message}"),
            )
            .with_hint("远程命令超时；可用 --timeout <秒> 调大（0 表示不限制），或改用更快/分页的查询。"),
            AppError::InvalidInput(message) => Self::new(
                "invalid_input",
                EXIT_INVALID_INPUT,
                format!("invalid input: {message}"),
            )
            .with_hint("核对参数：`mediterranean manifest` 或 `mediterranean guide <topic>`；可先用 --dry-run 预演。"),
            AppError::NotFound(message) => Self::new("not_found", EXIT_ERROR, format!("not found: {message}"))
                .with_hint("先运行 `mediterranean hosts` 或 `mediterranean host list` 核对名称/ID。"),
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
                .with_hint("SSH 连接或执行失败：确认主机可达、用户名与认证配置正确，可运行 `mediterranean host test <host>` 诊断。"),
            AppError::Internal(message) => {
                Self::new("internal_error", EXIT_ERROR, format!("internal error: {message}"))
            }
            AppError::Cloud(message) => {
                Self::new("cloud_error", EXIT_ERROR, format!("cloud error: {message}"))
                    .with_hint("云 API 调用失败：核对云账号/区域配置与网络，可用 `cloud account test` 诊断。")
            }
            AppError::Notify(message) => {
                Self::new("notify_error", EXIT_ERROR, format!("notify error: {message}"))
                    .with_hint("通知发送失败：检查渠道 URL、密钥与网络。")
            }
            AppError::Git(message) => Self::new("git_error", EXIT_ERROR, format!("git error: {message}"))
                .with_hint("Git 操作失败：确认仓库路径存在、是 git 仓库且远程可访问；可用 `mediterranean git status --repo <name>` 诊断。工作区有未提交修改时需显式 `--discard` 并获人工批准。"),
            AppError::GitLab(message) => {
                Self::new("gitlab_error", EXIT_ERROR, format!("gitlab error: {message}"))
                    .with_hint("GitLab 操作失败：核对 GitLab 地址、Access Token、TLS 与本地目录权限。")
            }
            AppError::Jenkins(message) => Self::new(
                "jenkins_error",
                EXIT_ERROR,
                format!("jenkins error: {message}"),
            )
            .with_hint("Jenkins 请求失败：核对服务器地址、用户名/API Token、TLS 与网络；可用 `mediterranean jenkins server test <name>` 诊断。"),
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

fn emit<T>(data: T, _started: Instant, human: impl FnOnce(&T)) -> Result<(), CliFailure> {
    human(&data);
    Ok(())
}

fn normalize_remote_exit(code: i32) -> i32 {
    if code == 0 {
        0
    } else if code < 0 {
        1
    } else if code > 255 {
        255
    } else {
        code
    }
}

fn native_exit_for_error(err: &AppError) -> i32 {
    match err {
        AppError::PolicyDenied { .. } | AppError::PolicyDeniedOnHost { .. } => EXIT_POLICY_DENIED,
        AppError::ConfirmationRequired { .. }
        | AppError::ConfirmationDenied { .. }
        | AppError::ApprovalInvalid(_) => EXIT_NEEDS_CONFIRMATION,
        AppError::InvalidInput(_) => EXIT_INVALID_INPUT,
        AppError::NotFound(_) | AppError::HostKey(_) | AppError::Ssh(_) | AppError::Timeout(_) => {
            EXIT_CONNECTION
        }
        _ => EXIT_ERROR,
    }
}

fn is_connection_error(err: &AppError) -> bool {
    matches!(
        err,
        AppError::NotFound(_) | AppError::HostKey(_) | AppError::Ssh(_) | AppError::Timeout(_)
    )
}

fn native_exec_failure(err: AppError) -> CliFailure {
    let exit = native_exit_for_error(&err);
    let mut text = String::new();
    match &err {
        AppError::ConfirmationRequired {
            rule_id,
            reason,
            target,
            command,
            approval_id,
            hosts,
        } => {
            text.push_str(&format!(
                "mediterranean: confirmation required ({rule_id}): {reason}\n"
            ));
            if hosts.len() > 1 {
                text.push_str(&format!("hosts: {}\n", hosts.join(",")));
            } else {
                text.push_str(&format!("host: {target}\n"));
            }
            text.push_str(&format!("command: {command}\n"));
            if let Some(id) = approval_id {
                text.push_str(&format!("approval_id: {id}\n"));
                text.push_str(&format!(
                    "approve in the desktop app or run `mediterranean approval approve {id}`, then retry the same command with --approval {id}\n"
                ));
            }
        }
        AppError::NotFound(_) => {
            text.push_str(&format!("mediterranean: {err}\n"));
            text.push_str("hint: run `mediterranean hosts` to list configured hosts\n");
        }
        AppError::HostKey(_) => {
            text.push_str(&format!("mediterranean: {err}\n"));
            text.push_str("hint: ask the user to test the connection in the desktop app or run `mediterranean host test <host>` in an interactive terminal; do not edit known_hosts\n");
        }
        AppError::ApprovalInvalid(_) => {
            text.push_str(&format!("mediterranean: {err}\n"));
            text.push_str("hint: rerun the same command to request a new approval\n");
        }
        _ => {
            text.push_str(&format!("mediterranean: {err}\n"));
        }
    }
    let mut failure = CliFailure::from(err);
    failure.exit = exit;
    failure.native_text = Some(text);
    failure
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApprovalWait {
    Approved,
    Denied,
    Expired,
    TimedOut,
    Consumed,
    Missing,
}

async fn wait_for_approval(
    app: &Arc<application::App>,
    id: &str,
    timeout_secs: u64,
) -> Result<ApprovalWait, CliFailure> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let now = chrono::Utc::now().timestamp_millis();
        match app.get_approval(id).await? {
            None => return Ok(ApprovalWait::Missing),
            Some(request) => match request.status.as_str() {
                "approved" => {
                    if now < request.expires_at {
                        return Ok(ApprovalWait::Approved);
                    }
                    return Ok(ApprovalWait::Expired);
                }
                "denied" => return Ok(ApprovalWait::Denied),
                "consumed" => return Ok(ApprovalWait::Consumed),
                _ => {
                    if now >= request.expires_at {
                        return Ok(ApprovalWait::Expired);
                    }
                }
            },
        }
        if Instant::now() >= deadline {
            return Ok(ApprovalWait::TimedOut);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        tokio::time::sleep(remaining.min(Duration::from_millis(500))).await;
    }
}

fn approval_wait_failure(
    outcome: ApprovalWait,
    approval_id: &str,
    rule_id: &str,
    reason: &str,
    target: &str,
    command: &str,
    hosts: &[String],
) -> CliFailure {
    let mut text = String::new();
    let (code, message) = match outcome {
        ApprovalWait::Denied => {
            text.push_str(&format!(
                "mediterranean: confirmation denied by human ({rule_id}): {reason}\n"
            ));
            push_approval_target_lines(&mut text, target, command, approval_id, hosts);
            ("confirmation_denied", format!("confirmation denied by human ({rule_id}): {reason}"))
        }
        ApprovalWait::TimedOut => {
            text.push_str(&format!(
                "mediterranean: confirmation still pending ({rule_id}): {reason}\n"
            ));
            push_approval_target_lines(&mut text, target, command, approval_id, hosts);
            text.push_str(&format!(
                "approve in the desktop app, then retry the same command with --approval {approval_id}\n"
            ));
            (
                "confirmation_required",
                format!("confirmation still pending ({rule_id}): wait timed out"),
            )
        }
        ApprovalWait::Expired | ApprovalWait::Consumed | ApprovalWait::Missing => {
            let state = match outcome {
                ApprovalWait::Expired => "expired",
                ApprovalWait::Consumed => "already used",
                _ => "not found",
            };
            text.push_str(&format!(
                "mediterranean: approval '{approval_id}' is {state}; rerun the original command to request a new approval\n"
            ));
            (
                "approval_invalid",
                format!("approval '{approval_id}' is {state}"),
            )
        }
        ApprovalWait::Approved => unreachable!("approved is handled by the caller"),
    };
    let mut failure = CliFailure::new(code, EXIT_NEEDS_CONFIRMATION, message);
    failure.native_text = Some(text);
    failure
}

fn push_approval_target_lines(
    text: &mut String,
    target: &str,
    command: &str,
    approval_id: &str,
    hosts: &[String],
) {
    if hosts.len() > 1 {
        text.push_str(&format!("hosts: {}\n", hosts.join(",")));
    } else {
        text.push_str(&format!("host: {target}\n"));
    }
    text.push_str(&format!("command: {command}\n"));
    text.push_str(&format!("approval_id: {approval_id}\n"));
}

async fn await_approval_decision(
    app: &Arc<application::App>,
    approval_id: &str,
    timeout_secs: u64,
    rule_id: &str,
    reason: &str,
    target: &str,
    command: &str,
    hosts: &[String],
) -> Result<(), CliFailure> {
    eprintln!(
        "mediterranean: waiting for human approval in the desktop app (up to {timeout_secs}s)..."
    );
    eprintln!("approval_id: {approval_id}");
    match wait_for_approval(app, approval_id, timeout_secs).await? {
        ApprovalWait::Approved => {
            eprintln!("mediterranean: approval granted, continuing...");
            Ok(())
        }
        other => Err(approval_wait_failure(
            other, approval_id, rule_id, reason, target, command, hosts,
        )),
    }
}

async fn prewait_existing_approval(
    app: &Arc<application::App>,
    data_dir: &Option<PathBuf>,
    approval_id: Option<&str>,
    timeout_secs: u64,
) -> Result<(), CliFailure> {
    if timeout_secs == 0 {
        return Ok(());
    }
    let Some(id) = approval_id else {
        return Ok(());
    };
    let Some(request) = app.get_approval(id).await? else {
        return Ok(());
    };
    if request.status == "consumed" {
        return Ok(());
    }
    if request.status == "pending" {
        notify_desktop_approval(data_dir, id);
    }
    let hosts: Vec<String> = if request.kind == "exec" {
        request
            .target
            .split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    await_approval_decision(
        app,
        id,
        timeout_secs,
        &request.rule_id,
        &request.reason,
        &request.target,
        &request.command,
        &hosts,
    )
    .await
}

/// Best-effort wake-up of the desktop approval UI. The request is already in
/// the shared SQLite queue; if launching fails the next GUI start still sees it.
fn notify_desktop_approval(data_dir: &Option<PathBuf>, approval_id: &str) {
    if std::env::var("MEDITERRANEAN_NO_DESKTOP_NOTIFY")
        .map(|value| value == "1")
        .unwrap_or(false)
    {
        return;
    }
    let Some(exe) = find_desktop_exe(data_dir) else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--approval-notify").arg(approval_id);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.spawn();
}

fn find_desktop_exe(data_dir: &Option<PathBuf>) -> Option<PathBuf> {
    if let Ok(path) = std::env::var("MEDITERRANEAN_DESKTOP_EXE") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let data_dir = data_dir
        .clone()
        .or_else(|| bootstrap::default_data_dir().ok());
    if let Some(dir) = &data_dir {
        if let Ok(raw) = std::fs::read_to_string(dir.join("desktop_exe_path.txt")) {
            let candidate = PathBuf::from(raw.trim());
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let name = if cfg!(windows) {
                "mediterranean-desktop.exe"
            } else {
                "mediterranean-desktop"
            };
            let candidate = parent.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let candidates = [
        r"D:\Program Files\Mediterranean\mediterranean-desktop.exe",
        r"C:\Program Files\Mediterranean\mediterranean-desktop.exe",
        r"C:\Program Files (x86)\Mediterranean\mediterranean-desktop.exe",
    ];
    for candidate in candidates {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(star_pos) = star {
            pi = star_pos + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetMode {
    Single,
    Batch,
}

async fn resolve_targets(
    app: &Arc<application::App>,
    spec: &str,
) -> Result<(Vec<Host>, TargetMode), AppError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("host target must not be empty".into()));
    }
    let batch_syntax = trimmed.contains(',')
        || trimmed.eq_ignore_ascii_case("all")
        || trimmed.contains('*')
        || trimmed.contains('?');
    if !batch_syntax {
        let host = app.resolve_host(trimmed).await?;
        return Ok((vec![host], TargetMode::Single));
    }
    let all_hosts = app.list_hosts().await?;
    let tokens: Vec<String> = if trimmed.eq_ignore_ascii_case("all") {
        vec!["all".to_string()]
    } else {
        trimmed
            .split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect()
    };
    if tokens.is_empty() {
        return Err(AppError::InvalidInput("host target must not be empty".into()));
    }
    let mut selected: Vec<Host> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for token in tokens {
        if token.eq_ignore_ascii_case("all") {
            for host in &all_hosts {
                if !seen.contains(&host.id) {
                    seen.push(host.id.clone());
                    selected.push(host.clone());
                }
            }
        } else if token.contains('*') || token.contains('?') {
            let mut matched = false;
            for host in &all_hosts {
                if glob_match(&token, &host.name) {
                    matched = true;
                    if !seen.contains(&host.id) {
                        seen.push(host.id.clone());
                        selected.push(host.clone());
                    }
                }
            }
            if !matched {
                return Err(AppError::NotFound(format!(
                    "no host matches pattern '{token}'"
                )));
            }
        } else {
            let host = app.resolve_host(&token).await?;
            if !seen.contains(&host.id) {
                seen.push(host.id.clone());
                selected.push(host);
            }
        }
    }
    if selected.is_empty() {
        return Err(AppError::NotFound(format!(
            "no hosts matched '{trimmed}'"
        )));
    }
    Ok((selected, TargetMode::Batch))
}

fn pipefail_bash_missing(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("bash: not found") || lower.contains("bash: command not found")
}

fn print_batch_outcomes(outcomes: &[BatchExecOutcome], pipefail: bool) -> i32 {
    let mut out = std::io::stdout().lock();
    let mut err_out = std::io::stderr().lock();
    let mut connection_failure = false;
    let mut local_failure: Option<i32> = None;
    let mut first_remote_nonzero: Option<i32> = None;
    for outcome in outcomes {
        match &outcome.result {
            Ok(output) => {
                let _ = writeln!(out, "==> {} <==", outcome.host);
                let _ = out.write_all(output.stdout.as_bytes());
                if !output.stdout.is_empty() && !output.stdout.ends_with('\n') {
                    let _ = writeln!(out);
                }
                if !output.stderr.is_empty() {
                    let _ = writeln!(err_out, "==> {} (stderr) <==", outcome.host);
                    let _ = err_out.write_all(output.stderr.as_bytes());
                    if !output.stderr.ends_with('\n') {
                        let _ = writeln!(err_out);
                    }
                }
                if pipefail && output.exit_code != 0 && pipefail_bash_missing(&output.stderr) {
                    let _ = writeln!(
                        err_out,
                        "mediterranean: --pipefail requires bash on {}; retry without --pipefail or avoid pipelines",
                        outcome.host
                    );
                }
                if output.exit_code != 0 && first_remote_nonzero.is_none() {
                    first_remote_nonzero = Some(normalize_remote_exit(output.exit_code));
                }
            }
            Err(err) => {
                if is_connection_error(err) {
                    connection_failure = true;
                } else if local_failure.is_none() {
                    local_failure = Some(native_exit_for_error(err));
                }
                let _ = writeln!(err_out, "==> {} (stderr) <==", outcome.host);
                let _ = writeln!(err_out, "mediterranean: {err}");
            }
        }
    }
    let _ = out.flush();
    let _ = err_out.flush();
    if connection_failure {
        EXIT_CONNECTION
    } else if let Some(code) = local_failure {
        code
    } else {
        first_remote_nonzero.unwrap_or(EXIT_OK)
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let started = Instant::now();
    let code = match run(cli, started).await {
        Ok(()) => EXIT_OK,
        Err(failure) => {
            if failure.silent {
                // Native mode: stdout/stderr were already passed through.
            } else if let Some(text) = &failure.native_text {
                eprint!("{text}");
                if !text.ends_with('\n') {
                    eprintln!();
                }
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
    let data_dir = cli.data_dir.clone();
    match cli.command {
        Commands::Manifest => {
            let manifest = manifest::build_manifest();
            let text = serde_json::to_string_pretty(&manifest)
                .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
            println!("{text}");
            Ok(())
        }
        Commands::Guide { topic } => handle_guide(topic, started),
        Commands::Agent { command } => handle_agent(command, started),
        command => {
            let app = bootstrap::build_app(
                data_dir.clone(),
                Arc::new(CliConfirmer),
                Arc::new(CliApprover),
            )
            .await
            .map_err(|e| CliFailure::new("bootstrap_error", EXIT_ERROR, e.to_string()))?;
            run_with_app(app, command, data_dir, started).await
        }
    }
}

async fn run_with_app(
    app: Arc<application::App>,
    command: Commands,
    data_dir: Option<PathBuf>,
    started: Instant,
) -> Result<(), CliFailure> {
    match command {
        Commands::Manifest | Commands::Guide { .. } | Commands::Agent { .. } => {
            unreachable!("handled before app bootstrap")
        }
        Commands::Hosts => {
            let hosts = app.list_hosts().await?;
            let names: Vec<String> = hosts.iter().map(|host| host.name.clone()).collect();
            emit(json!({ "hosts": &names }), started, |_| {
                for name in &names {
                    println!("{name}");
                }
            })?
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
                emit(&host, started, |host| {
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
                emit(&host, started, |host| {
                    println!(
                        "updated host '{}' ({}) {}@{}:{}",
                        host.name, host.id, host.username, host.address, host.port
                    );
                })?
            }
            HostCmd::List => {
                let hosts = app.list_hosts().await?;
                emit(json!({ "hosts": &hosts }),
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
                emit(&removed, started, |removed| {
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
                    emit(json!({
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
                    emit(json!({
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
                emit(&summary, started, |summary| {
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
            let target_spec = args
                .target
                .clone()
                .or_else(|| args.host.clone())
                .ok_or_else(|| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, "missing host target")
                        .with_hint(
                            "usage: mediterranean exec <host|hosts|pattern|all> '<linux command>'",
                        )
                })?;
            let command = args
                .command
                .clone()
                .or_else(|| args.cmd.clone())
                .ok_or_else(|| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, "missing command")
                        .with_hint(
                            "usage: mediterranean exec <host|hosts|pattern|all> '<linux command>'",
                        )
                })?;
            let (hosts, mode) = resolve_targets(&app, &target_spec)
                .await
                .map_err(native_exec_failure)?;

            if args.dry_run {
                for host in &hosts {
                    let input = PolicyCheckInput {
                        command: command.clone(),
                        host_name: Some(host.name.clone()),
                        host_tags: host.tags.clone(),
                    };
                    let decision = app.check_policy(&input);
                    match decision {
                        PolicyDecision::Allow => {
                            if mode == TargetMode::Single {
                                println!("host: {}\ndecision: allow\nwould_execute: true", host.name);
                            } else {
                                println!("{}: allow (would_execute=true)", host.name);
                            }
                        }
                        PolicyDecision::Deny { rule_id, reason } => {
                            if mode == TargetMode::Single {
                                println!(
                                    "host: {}\ndecision: deny\nrule: {rule_id}\nreason: {reason}\nwould_execute: false",
                                    host.name
                                );
                            } else {
                                println!("{}: deny ({rule_id}: {reason})", host.name);
                            }
                        }
                        PolicyDecision::RequireConfirm { rule_id, reason } => {
                            if mode == TargetMode::Single {
                                println!(
                                    "host: {}\ndecision: require_confirm\nrule: {rule_id}\nreason: {reason}\nwould_execute: false",
                                    host.name
                                );
                            } else {
                                println!("{}: require_confirm ({rule_id}: {reason})", host.name);
                            }
                        }
                    }
                }
                return Ok(());
            }

            let wait_secs = args.wait_approval.unwrap_or(0);
            let options = ExecOptions {
                approval_id: args.approval.clone(),
                timeout: if args.timeout == 0 {
                    None
                } else {
                    Some(Duration::from_secs(args.timeout))
                },
                actor: Some("cli".to_string()),
                pipefail: args.pipefail,
            };
            prewait_existing_approval(&app, &data_dir, options.approval_id.as_deref(), wait_secs)
                .await?;

            match mode {
                TargetMode::Single => {
                    let host = &hosts[0];
                    let mut run_options = options.clone();
                    let mut waited = false;
                    let output = loop {
                        match app
                            .exec_command_with_options(&host.name, None, &command, run_options.clone())
                            .await
                        {
                            Ok(output) => break output,
                            Err(AppError::ConfirmationRequired {
                                rule_id,
                                reason,
                                target,
                                command: requested_command,
                                approval_id,
                                hosts: requested_hosts,
                            }) => {
                                let Some(id) = approval_id else {
                                    return Err(native_exec_failure(AppError::ConfirmationRequired {
                                        rule_id,
                                        reason,
                                        target,
                                        command: requested_command,
                                        approval_id: None,
                                        hosts: requested_hosts,
                                    }));
                                };
                                notify_desktop_approval(&data_dir, &id);
                                if wait_secs > 0 && !waited {
                                    await_approval_decision(
                                        &app,
                                        &id,
                                        wait_secs,
                                        &rule_id,
                                        &reason,
                                        &target,
                                        &requested_command,
                                        &requested_hosts,
                                    )
                                    .await?;
                                    run_options.approval_id = Some(id);
                                    waited = true;
                                    continue;
                                }
                                return Err(native_exec_failure(AppError::ConfirmationRequired {
                                    rule_id,
                                    reason,
                                    target,
                                    command: requested_command,
                                    approval_id: Some(id),
                                    hosts: requested_hosts,
                                }));
                            }
                            Err(err) => return Err(native_exec_failure(err)),
                        }
                    };
                    let mut stdout = std::io::stdout().lock();
                    let _ = stdout.write_all(output.stdout.as_bytes());
                    let _ = stdout.flush();
                    let mut stderr = std::io::stderr().lock();
                    let _ = stderr.write_all(output.stderr.as_bytes());
                    if args.pipefail
                        && output.exit_code != 0
                        && pipefail_bash_missing(&output.stderr)
                    {
                        let _ = writeln!(
                            stderr,
                            "mediterranean: --pipefail requires bash on the remote host; retry without --pipefail or avoid pipelines"
                        );
                    }
                    let _ = stderr.flush();
                    if output.exit_code != 0 {
                        return Err(CliFailure::silent_exit(normalize_remote_exit(
                            output.exit_code,
                        )));
                    }
                }
                TargetMode::Batch => {
                    let mut run_options = options.clone();
                    let mut waited = false;
                    let outcomes = loop {
                        match app
                            .exec_commands_batch(hosts.clone(), &command, run_options.clone())
                            .await
                        {
                            Ok(outcomes) => break outcomes,
                            Err(AppError::ConfirmationRequired {
                                rule_id,
                                reason,
                                target,
                                command: requested_command,
                                approval_id,
                                hosts: requested_hosts,
                            }) => {
                                let Some(id) = approval_id else {
                                    return Err(native_exec_failure(AppError::ConfirmationRequired {
                                        rule_id,
                                        reason,
                                        target,
                                        command: requested_command,
                                        approval_id: None,
                                        hosts: requested_hosts,
                                    }));
                                };
                                notify_desktop_approval(&data_dir, &id);
                                if wait_secs > 0 && !waited {
                                    await_approval_decision(
                                        &app,
                                        &id,
                                        wait_secs,
                                        &rule_id,
                                        &reason,
                                        &target,
                                        &requested_command,
                                        &requested_hosts,
                                    )
                                    .await?;
                                    run_options.approval_id = Some(id);
                                    waited = true;
                                    continue;
                                }
                                return Err(native_exec_failure(AppError::ConfirmationRequired {
                                    rule_id,
                                    reason,
                                    target,
                                    command: requested_command,
                                    approval_id: Some(id),
                                    hosts: requested_hosts,
                                }));
                            }
                            Err(err) => return Err(native_exec_failure(err)),
                        }
                    };
                    let exit = print_batch_outcomes(&outcomes, args.pipefail);
                    if exit != EXIT_OK {
                        return Err(CliFailure::silent_exit(exit));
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
                        .with_hint("推荐：echo $TOKEN | mediterranean jenkins server add --url <url> --username <user> --token-stdin")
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
                    emit(&server, started, |server| {
                        println!(
                            "added jenkins server '{}' url={} username={} id={}",
                            server.name, server.url, server.username, server.id
                        );
                    })?
                }
                JenkinsServerCmd::List => {
                    let servers = app.list_jenkins_servers().await?;
                    emit(json!({ "servers": &servers }),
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
                    emit(json!({ "removed": &removed }),
                        started,
                        |_| println!("removed jenkins server '{}'", removed.name),
                    )?
                }
                JenkinsServerCmd::Test { server } => {
                    let result = app.test_jenkins_server(&server).await?;
                    emit(json!({ "server": server, "result": result }),
                        started,
                        |_| println!("jenkins ok: {result}"),
                    )?
                }
            },
            JenkinsCmd::Sync { server } => {
                let result = app.sync_jenkins(server.as_deref()).await?;
                emit(&result, started, |result| {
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
                emit(json!({ "jobs": &jobs }),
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
                emit(json!({ "job": job, "builds": &builds }),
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
                emit(&result, started, |result| {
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
                    emit(&repo, started, |repo| {
                        println!(
                            "registered git repo '{}' path={} service={} remote={}",
                            repo.name, repo.path, repo.service, repo.remote
                        );
                    })?
                }
                GitRepoCmd::List => {
                    let repos = app.list_git_repos().await?;
                    emit(json!({ "repos": &repos }),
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
                    emit(json!({ "removed": &removed }),
                        started,
                        |_| println!("unregistered git repo '{}'", removed.name),
                    )?
                }
            },
            GitCmd::Status { repo } => {
                if let Some(reference) = repo {
                    let view = app.git_repo_status(&reference).await?;
                    emit(&view, started, |view| {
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
                    emit(json!({ "repos": &views }),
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
                    .with_hint("检查远程地址、网络与凭据（使用系统 git 配置）；可运行 `mediterranean git status --repo <name>` 诊断。")
                    );
                }
                emit(json!({ "reports": &reports }),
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
                emit(json!({ "repo": repo, "commits": &commits }),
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
                wait_approval,
            } => {
                let wait_secs = wait_approval.unwrap_or(0);
                let mut opts = application::OperationOptions::cli(approval);
                prewait_existing_approval(
                    &app,
                    &data_dir,
                    opts.approval_id.as_deref(),
                    wait_secs,
                )
                .await?;
                let mut waited = false;
                let result = loop {
                    let request = application::GitSwitchRequest {
                        rev: rev.clone(),
                        env: env.clone(),
                        discard,
                        dry_run,
                    };
                    match app.switch_git_repo(&repo, request, &opts).await {
                        Ok(result) => break result,
                        Err(AppError::ConfirmationRequired {
                            rule_id,
                            reason,
                            target,
                            command: requested_command,
                            approval_id,
                            hosts: requested_hosts,
                        }) => {
                            let Some(id) = approval_id else {
                                return Err(AppError::ConfirmationRequired {
                                    rule_id,
                                    reason,
                                    target,
                                    command: requested_command,
                                    approval_id: None,
                                    hosts: requested_hosts,
                                }
                                .into());
                            };
                            notify_desktop_approval(&data_dir, &id);
                            if wait_secs > 0 && !waited {
                                await_approval_decision(
                                    &app,
                                    &id,
                                    wait_secs,
                                    &rule_id,
                                    &reason,
                                    &target,
                                    &requested_command,
                                    &requested_hosts,
                                )
                                .await?;
                                opts.approval_id = Some(id);
                                waited = true;
                                continue;
                            }
                            return Err(AppError::ConfirmationRequired {
                                rule_id,
                                reason,
                                target,
                                command: requested_command,
                                approval_id: Some(id),
                                hosts: requested_hosts,
                            }
                            .into());
                        }
                        Err(err) => return Err(err.into()),
                    }
                };
                emit(&result, started, |result| {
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
                emit(json!({ "input": &input, "decision": &decision }),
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
                emit(json!({ "rules": &rules, "operation_rules": &operation_rules }),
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
                emit(json!({ "key": key, "stored": true }),
                    started,
                    |_| println!("secret '{key}' stored"),
                )?
            }
            VaultCmd::Get { key } => {
                let value = app.vault_get(&key).await?.ok_or_else(|| {
                    CliFailure::new("not_found", EXIT_ERROR, format!("secret '{key}' not found"))
                })?;
                emit(json!({ "key": key, "value": value }),
                    started,
                    |_| println!("{value}"),
                )?
            }
            VaultCmd::Delete { key } => {
                let removed = app.vault_delete(&key).await?;
                emit(json!({ "key": key, "removed": removed }),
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
                emit(json!({ "keys": &keys }),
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
                emit(json!({ "known_hosts": &known }),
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
                emit(json!({ "host": host, "port": port, "removed": removed }),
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
                    emit(&account, started, |account| {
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
                    emit(&account, started, |account| {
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
                    emit(json!({ "accounts": &accounts }),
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
                    emit(&removed, started, |account| {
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
                    emit(json!({ "message": message, "saved": saved }),
                        started,
                        |_| println!("{message}"),
                    )?
                }
            },
            CloudCmd::Sync { account, period } => {
                let results = app
                    .sync_cloud(account.as_deref(), period.as_deref())
                    .await?;
                emit(json!({ "results": &results }),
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
                emit(json!({ "instances": &instances }),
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
                emit(&record, started, |record| {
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
                    emit(&source, started, |source| {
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
                    emit(&source, started, |source| {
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
                    emit(json!({ "sources": &sources }),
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
                    emit(&removed, started, |source| {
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
                    emit(json!({ "message": message, "saved": saved }),
                        started,
                        |_| println!("{message}"),
                    )?
                }
            },
            RegistryCmd::Sync { source } => {
                let results = app.sync_registry(source.as_deref()).await?;
                emit(json!({ "results": &results }),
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
                emit(json!({ "services": &services }),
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
                emit(json!({ "instances": &instances }),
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
                emit(json!({ "configs": &configs }),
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
                emit(&graph, started, |graph| {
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
                let runtime = app.clone().get_architecture_runtime().await?;
                emit(&runtime,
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
                    emit(&channel, started, |channel| {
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
                    emit(json!({ "channels": &channels }),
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
                    emit(&removed, started, |channel| {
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
                    emit(&rule, started, |rule| {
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
                    emit(json!({ "rules": &rules }),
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
                    emit(&removed, started, |rule| {
                        println!("removed rule '{}' ({})", rule.name, rule.id);
                    })?
                }
            },
            AlertCmd::Test { channel, message } => {
                if let Some(channel) = channel {
                    let record = app
                        .test_notification_channel(&channel, message.as_deref())
                        .await?;
                    emit(&record, started, |record| {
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
                    emit(&result, started, |result| {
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
                emit(json!({ "alerts": &alerts }),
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
            let jenkins_jobs = app.list_jenkins_jobs(None, None, None).await?;
            let git_repos = app.list_git_repos().await?;
            let resolved_data_dir = data_dir
                .clone()
                .or_else(|| bootstrap::default_data_dir().ok())
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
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
        }
        Commands::Approval { command } => match command {
            ApprovalCmd::List { pending, limit } => {
                let approvals = app.list_approvals(pending, limit).await?;
                emit(json!({ "approvals": &approvals }),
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
                decide_approval_interactive(&app, &id, true, started).await?
            }
            ApprovalCmd::Deny { id } => {
                decide_approval_interactive(&app, &id, false, started).await?
            }
        },
        Commands::Activity { command } => match command {
            ActivityCmd::List { limit } => {
                let records = app.list_activity(limit).await?;
                emit(json!({ "activity": &records }),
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

fn handle_guide(topic: Option<String>, _started: Instant) -> Result<(), CliFailure> {
    match topic {
        None => {
            println!("可用主题（mediterranean guide <topic>）：");
            for item in guide::topics() {
                println!("  {:<10} {}", item.name, item.summary);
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
            print!("{content}");
            if !content.ends_with('\n') {
                println!();
            }
            Ok(())
        }
    }
}

fn handle_agent(command: AgentCmd, started: Instant) -> Result<(), CliFailure> {
    match command {
        AgentCmd::Install(args) => {
            let scope = agent::Scope::parse(&args.scope).map_err(|e| {
                CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                    .with_hint("--scope 可选：user, project")
            })?;
            let targets = match args.target.as_deref() {
                Some(value) => Some(agent::parse_targets(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e).with_hint(format!(
                        "--target 可选：{} 或逗号列表 / all",
                        agent::Target::ALL.join(", ")
                    ))
                })?),
                None => None,
            };
            let result = agent::install_cli(
                args.install_dir.as_deref(),
                targets.as_deref(),
                scope,
                args.root.as_deref(),
                args.skip_path,
                args.skip_setup,
            )
            .map_err(|e| {
                CliFailure::new("internal_error", EXIT_ERROR, e)
                    .with_hint("确认安装目录可写、没有正在占用 CLI 的进程后重试")
            })?;
            emit(&result, started, |result| {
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
            let targets = match args.target.as_deref() {
                Some(value) => agent::parse_targets(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e).with_hint(format!(
                        "--target 可选：{} 或逗号列表 / all",
                        agent::Target::ALL.join(", ")
                    ))
                })?,
                None => {
                    let root = agent::resolve_root(scope, args.root.as_deref())
                        .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
                    agent::Target::detect_all(&root)
                }
            };
            let result = agent::setup_targets(&targets, scope, args.root.as_deref(), args.dry_run)
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            emit(&result, started, |result| {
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
            let targets = match args.target.as_deref() {
                Some(value) => Some(agent::parse_targets(value).map_err(|e| {
                    CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                })?),
                None => None,
            };
            let scope = agent::Scope::parse(&args.scope).map_err(|e| {
                CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e)
                    .with_hint("--scope 可选：user, project")
            })?;
            let result = agent::check_targets(targets.as_deref(), scope, args.root.as_deref())
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            emit(&result, started, |result| {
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
                if let Some(hint) = &result.on_path_hint {
                    println!("path hint: {hint}");
                }
            })?
        }
        AgentCmd::Print { kind } => {
            let content = agent::print_kind(&kind)
                .map_err(|e| CliFailure::new("invalid_input", EXIT_INVALID_INPUT, e))?;
            print!("{content}");
            if !content.ends_with('\n') {
                println!();
            }
        }
        AgentCmd::Bootstrap => {
            let content = agent::bootstrap_md();
            print!("{content}");
            if !content.ends_with('\n') {
                println!();
            }
        }
    }
    Ok(())
}

async fn decide_approval_interactive(
    app: &Arc<application::App>,
    id: &str,
    approve: bool,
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
    emit(&updated, started, |request| {
        println!("approval {} is now {}", request.id, request.status);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matching_and_remote_exit_normalization() {
        assert!(glob_match("prod-*", "prod-01"));
        assert!(glob_match("prod-0?", "prod-01"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("a*b*c", "axbyc"));
        assert!(!glob_match("prod-*", "test-01"));
        assert!(!glob_match("prod-0?", "prod-010"));
        assert_eq!(normalize_remote_exit(0), 0);
        assert_eq!(normalize_remote_exit(2), 2);
        assert_eq!(normalize_remote_exit(300), 255);
        assert_eq!(normalize_remote_exit(-1), 1);
    }
}

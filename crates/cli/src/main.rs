use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use application::AppError;
use async_trait::async_trait;
use clap::{Args, Parser, Subcommand};
use domain::{PolicyCheckInput, PolicyDecision};
use ports::{ConfirmOutcome, ConfirmRequest, Confirmer, HostKeyApprover, PortError};
use serde::Serialize;
use serde_json::{Value, json};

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
        /// Module name: system-overview | log-view | files | arthas
        name: String,
        /// Host id or name
        #[arg(long)]
        host: String,
        /// JSON object with module parameters
        #[arg(long, default_value = "{}")]
        params: String,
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
        secret_access_key: String,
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
    /// Path to a private key file
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key
    #[arg(long)]
    passphrase: Option<String>,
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
    /// Switch to private-key auth using this key file
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key (set/update; empty string clears it)
    #[arg(long)]
    passphrase: Option<String>,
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
    /// Private key file to test (not saved)
    #[arg(long, value_name = "PATH")]
    identity_file: Option<PathBuf>,
    /// Passphrase for the private key (not saved)
    #[arg(long)]
    passphrase: Option<String>,
}

#[derive(Args, Debug)]
struct ExecArgs {
    /// Host id or name
    #[arg(long)]
    host: String,
    /// Command to execute
    #[arg(long)]
    cmd: String,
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
        value: String,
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
}

impl CliFailure {
    fn new(code: &'static str, exit: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            exit,
            message: message.into(),
        }
    }
}

impl From<AppError> for CliFailure {
    fn from(err: AppError) -> Self {
        let message = err.to_string();
        match err {
            AppError::PolicyDenied { .. } => Self::new("policy_denied", EXIT_POLICY_DENIED, message),
            AppError::ConfirmationRequired { .. } => {
                Self::new("confirmation_required", EXIT_NEEDS_CONFIRMATION, message)
            }
            AppError::ConfirmationDenied { .. } => {
                Self::new("confirmation_denied", EXIT_NEEDS_CONFIRMATION, message)
            }
            AppError::InvalidInput(_) => Self::new("invalid_input", EXIT_INVALID_INPUT, message),
            AppError::NotFound(_) => Self::new("not_found", EXIT_ERROR, message),
            AppError::HostKey(_) => Self::new("host_key_error", EXIT_ERROR, message),
            AppError::Storage(_) => Self::new("storage_error", EXIT_ERROR, message),
            AppError::Vault(_) => Self::new("vault_error", EXIT_ERROR, message),
            AppError::Ssh(_) => Self::new("ssh_error", EXIT_ERROR, message),
            AppError::Internal(_) => Self::new("internal_error", EXIT_ERROR, message),
            AppError::Cloud(_) => Self::new("cloud_error", EXIT_ERROR, message),
            AppError::Notify(_) => Self::new("notify_error", EXIT_ERROR, message),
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

fn envelope_err(code: &str, message: &str, started: Instant) -> Value {
    json!({
        "ok": false,
        "data": Value::Null,
        "error": { "code": code, "message": message },
        "meta": meta(started),
    })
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
                let text = serde_json::to_string_pretty(&envelope_err(
                    failure.code,
                    &failure.message,
                    started,
                ))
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
            }
            failure.exit
        }
    };
    std::process::exit(code);
}

async fn run(cli: Cli, started: Instant) -> Result<(), CliFailure> {
    if let Commands::Manifest = cli.command {
        let manifest = manifest::build_manifest();
        let text = serde_json::to_string_pretty(&manifest)
            .map_err(|e| CliFailure::new("internal_error", EXIT_ERROR, e.to_string()))?;
        println!("{text}");
        return Ok(());
    }

    let app = bootstrap::build_app(
        cli.data_dir.clone(),
        Arc::new(CliConfirmer),
        Arc::new(CliApprover),
    )
    .await
    .map_err(|e| CliFailure::new("bootstrap_error", EXIT_ERROR, e.to_string()))?;

    let json_mode = cli.json;
    match cli.command {
        Commands::Manifest => unreachable!("handled above"),
        Commands::Host { command } => match command {
            HostCmd::Add(args) => {
                let host = app
                    .add_host(application::NewHost {
                        name: args.name,
                        address: args.address,
                        port: args.port,
                        username: args.username,
                        password: args.password,
                        identity_file: args
                            .identity_file
                            .map(|p| p.to_string_lossy().into_owned()),
                        passphrase: args.passphrase,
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
                let host = app
                    .update_host(
                        &args.host,
                        application::HostUpdate {
                            name: args.name,
                            address: args.address,
                            port: args.port,
                            username: args.username,
                            password: args.password,
                            identity_file: args
                                .identity_file
                                .map(|p| p.to_string_lossy().into_owned()),
                            passphrase: args.passphrase,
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
                if let Some(address) = args.address {
                    let fingerprint = app
                        .test_connection_draft(application::TestHostInput {
                            existing_id: args.host.clone(),
                            address: address.clone(),
                            port: args.port.unwrap_or(22),
                            username: args.username.unwrap_or_default(),
                            password: args.password,
                            identity_file: args
                                .identity_file
                                .map(|p| p.to_string_lossy().into_owned()),
                            passphrase: args.passphrase,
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
            let output = app.exec_command(&args.host, &args.cmd).await?;
            let value = json!({
                "host": args.host,
                "stdout": output.stdout,
                "stderr": output.stderr,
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
                emit(
                    json_mode,
                    json!({ "rules": &rules }),
                    started,
                    |_| {
                        for rule in &rules {
                            let effect = match rule.effect {
                                domain::PolicyEffect::Deny => "deny",
                                domain::PolicyEffect::RequireConfirm => "require_confirm",
                            };
                            println!("[{effect}] {} - {}", rule.id, rule.description);
                        }
                    },
                )?
            }
        },
        Commands::Vault { command } => match command {
            VaultCmd::Set { key, value } => {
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
            ModuleCmd::Run { name, host, params } => {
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
                let result = app.run_module(&host, &name, parsed).await?;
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
                    regions,
                } => {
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
                    let account = app
                        .update_cloud_account(
                            &args.reference,
                            application::CloudAccountUpdate {
                                name: args.name,
                                provider: args.provider,
                                access_key_id: args.access_key_id,
                                secret_access_key: args.secret_access_key,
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
                    let saved = args.reference.is_some()
                        && args.provider.is_none()
                        && args.access_key_id.is_none()
                        && args.secret_access_key.is_none()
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
                            secret_access_key: args.secret_access_key,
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
                            secret_access_key: args.secret_access_key,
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
                } => {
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
                    let source = app
                        .update_registry_source(
                            &args.reference,
                            application::RegistrySourceUpdate {
                                name: args.name,
                                provider: args.provider,
                                server_url: args.server_url,
                                username: args.username,
                                password: args.password,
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
                    let saved = args.reference.is_some()
                        && args.provider.is_none()
                        && args.server_url.is_none()
                        && args.username.is_none()
                        && args.password.is_none();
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
                            password: args.password,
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
                            password: args.password,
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
                } => {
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
    }
    Ok(())
}

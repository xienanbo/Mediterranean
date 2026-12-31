//! SQLite adapter: hosts and known-hosts persistence.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{
    ActivityRecord, AlertDelivery, AlertRecord, AlertRule, ApprovalRequest, AuthMethod,
    CloudAccount, CloudCostItem, CloudCostRecord, CloudFinanceOverview, CloudInstance, CloudResource, GitEnvProfile,
    GitLabAccount, GitRepo, Host, RepoEnvBranch, JenkinsJob, JenkinsServer, KnownHost, MessageActionMeta, MessageCounts,
    MessageFilter, MessageLevel, MessageRecord, NotificationChannel, RegistryConfig,
    RegistrySource, ServiceInstance,
};
use ports::{
    ActivityStore, AlertStore, ApprovalStore, CloudStore, GitLabStore, GitRepoStore,
    HostRepository, JenkinsStore, KnownHostsStore, MessageStore, NewActivity, PortError,
    RegistryStore,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};

pub struct SqliteStore {
    pool: SqlitePool,
}

impl SqliteStore {
    pub async fn connect(path: &Path) -> Result<Self, PortError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| PortError::Storage(format!("create data dir: {e}")))?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .map_err(|e| PortError::Storage(format!("open sqlite db: {e}")))?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS hosts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                address TEXT NOT NULL,
                port INTEGER NOT NULL,
                username TEXT NOT NULL,
                auth_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                managed_by TEXT,
                cloud_account_id TEXT,
                cloud_provider TEXT,
                cloud_instance_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        // Migration for databases created before cloud-managed host columns.
        let host_columns: BTreeSet<String> = sqlx::query("PRAGMA table_info(hosts)")
            .fetch_all(&pool)
            .await
            .map_err(storage_err)?
            .iter()
            .filter_map(|row| row.try_get::<String, _>("name").ok())
            .collect();
        for (column, definition) in [
            ("managed_by", "TEXT"),
            ("cloud_account_id", "TEXT"),
            ("cloud_provider", "TEXT"),
            ("cloud_instance_id", "TEXT"),
        ] {
            if !host_columns.contains(column) {
                sqlx::query(&format!("ALTER TABLE hosts ADD COLUMN {column} {definition}"))
                    .execute(&pool)
                    .await
                    .map_err(storage_err)?;
            }
        }

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS known_hosts (
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                fingerprint TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (host, port)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS cloud_accounts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                provider TEXT NOT NULL,
                access_key_id TEXT NOT NULL,
                regions_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS cloud_instances (
                account_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                name TEXT NOT NULL,
                region TEXT NOT NULL,
                zone TEXT,
                instance_type TEXT,
                status TEXT NOT NULL,
                public_ip TEXT,
                private_ip TEXT,
                os_name TEXT,
                tags_json TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (account_id, instance_id)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS cloud_costs (
                account_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                period TEXT NOT NULL,
                currency TEXT NOT NULL,
                total REAL NOT NULL,
                by_product_json TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (account_id, period)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS cloud_resources (
                account_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                resource_type TEXT NOT NULL,
                resource_id TEXT NOT NULL,
                name TEXT NOT NULL,
                region TEXT NOT NULL,
                status TEXT,
                data_json TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (account_id, resource_type, resource_id)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS cloud_finance_cache (
                account_id TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                fetched_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS registry_sources (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                provider TEXT NOT NULL,
                server_url TEXT NOT NULL,
                namespace TEXT NOT NULL,
                group_name TEXT NOT NULL,
                username TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS registry_service_instances (
                registry_id TEXT NOT NULL,
                namespace TEXT NOT NULL,
                group_name TEXT NOT NULL,
                service TEXT NOT NULL,
                ip TEXT NOT NULL,
                port INTEGER NOT NULL,
                healthy INTEGER NOT NULL,
                enabled INTEGER NOT NULL,
                weight REAL,
                cluster TEXT NOT NULL,
                metadata_json TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (registry_id, namespace, group_name, service, ip, port)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS registry_configs (
                registry_id TEXT NOT NULL,
                namespace TEXT NOT NULL,
                group_name TEXT NOT NULL,
                data_id TEXT NOT NULL,
                config_type TEXT NOT NULL,
                app_name TEXT,
                description TEXT,
                content TEXT NOT NULL,
                md5 TEXT,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (registry_id, namespace, group_name, data_id)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS notification_channels (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                kind TEXT NOT NULL,
                url TEXT NOT NULL,
                has_secret INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS alert_rules (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                event_types_json TEXT NOT NULL,
                channel_ids_json TEXT NOT NULL,
                cooldown_seconds INTEGER NOT NULL,
                enabled INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS alerts (
                id TEXT PRIMARY KEY,
                rule_id TEXT,
                rule_name TEXT,
                event_type TEXT NOT NULL,
                severity TEXT NOT NULL,
                title TEXT NOT NULL,
                message TEXT NOT NULL,
                dedup_key TEXT NOT NULL,
                deliveries_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS alert_cooldowns (
                rule_id TEXT NOT NULL,
                dedup_key TEXT NOT NULL,
                last_sent_at TEXT NOT NULL,
                PRIMARY KEY (rule_id, dedup_key)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                dedup_key TEXT,
                level TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL,
                content TEXT NOT NULL,
                page TEXT NOT NULL,
                page_id TEXT,
                created_at INTEGER NOT NULL,
                is_read INTEGER NOT NULL DEFAULT 0,
                muteable INTEGER NOT NULL DEFAULT 1,
                interactive INTEGER NOT NULL DEFAULT 0,
                actions_json TEXT NOT NULL DEFAULT '[]'
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_messages_created
             ON messages(created_at DESC, id DESC)",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query("CREATE INDEX IF NOT EXISTS idx_messages_key ON messages(dedup_key)")
            .execute(&pool)
            .await
            .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS approvals (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                command TEXT NOT NULL,
                rule_id TEXT NOT NULL,
                reason TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL,
                decided_at INTEGER,
                decided_via TEXT,
                consumed_at INTEGER
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_approvals_status
             ON approvals(status, created_at DESC)",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS activity (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                actor TEXT NOT NULL,
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                command TEXT,
                ok INTEGER NOT NULL,
                exit_code INTEGER,
                summary TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_activity_ts ON activity(ts DESC, id DESC)",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS jenkins_servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                url TEXT NOT NULL,
                username TEXT NOT NULL,
                verify_tls INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS jenkins_jobs (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                name TEXT NOT NULL,
                full_name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '',
                url TEXT NOT NULL,
                color TEXT,
                service TEXT NOT NULL,
                environment TEXT NOT NULL,
                last_build_number INTEGER,
                last_build_result TEXT,
                last_success_number INTEGER,
                last_success_time INTEGER,
                last_success_duration_ms INTEGER,
                last_failure_number INTEGER,
                last_failure_time INTEGER,
                last_duration_ms INTEGER,
                synced_at INTEGER NOT NULL,
                UNIQUE(server_id, name)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        let jenkins_job_columns: BTreeSet<String> = sqlx::query("PRAGMA table_info(jenkins_jobs)")
            .fetch_all(&pool)
            .await
            .map_err(storage_err)?
            .iter()
            .filter_map(|row| row.try_get::<String, _>("name").ok())
            .collect();
        if !jenkins_job_columns.contains("group_name") {
            sqlx::query("ALTER TABLE jenkins_jobs ADD COLUMN group_name TEXT NOT NULL DEFAULT ''")
                .execute(&pool)
                .await
                .map_err(storage_err)?;
        }
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS idx_jenkins_jobs_server
             ON jenkins_jobs(server_id, service, environment)",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS git_repos (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                path TEXT NOT NULL,
                service TEXT NOT NULL,
                remote TEXT NOT NULL DEFAULT 'origin',
                account_id TEXT,
                created_at INTEGER NOT NULL,
                last_fetch_at INTEGER,
                last_fetch_ok INTEGER,
                last_fetch_error TEXT
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        let git_repo_columns: BTreeSet<String> = sqlx::query("PRAGMA table_info(git_repos)")
            .fetch_all(&pool)
            .await
            .map_err(storage_err)?
            .iter()
            .filter_map(|row| row.try_get::<String, _>("name").ok())
            .collect();
        if !git_repo_columns.contains("account_id") {
            sqlx::query("ALTER TABLE git_repos ADD COLUMN account_id TEXT")
                .execute(&pool)
                .await
                .map_err(storage_err)?;
        }
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS gitlab_accounts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                url TEXT NOT NULL,
                local_dir TEXT NOT NULL,
                verify_tls INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS git_envs (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                domain TEXT NOT NULL DEFAULT '',
                jenkins_env TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS git_repo_env_branches (
                repo_id TEXT NOT NULL,
                env_id TEXT NOT NULL,
                branch TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY(repo_id, env_id)
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_err)?;

        Ok(Self { pool })
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

fn storage_err(err: sqlx::Error) -> PortError {
    PortError::Storage(err.to_string())
}

fn row_to_host(row: &sqlx::sqlite::SqliteRow) -> Result<Host, PortError> {
    let auth_json: String = row.try_get("auth_json").map_err(storage_err)?;
    let tags_json: String = row.try_get("tags_json").map_err(storage_err)?;
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
    let auth: AuthMethod = serde_json::from_str(&auth_json)
        .map_err(|e| PortError::Storage(format!("decode host auth: {e}")))?;
    let tags: Vec<String> = serde_json::from_str(&tags_json)
        .map_err(|e| PortError::Storage(format!("decode host tags: {e}")))?;
    let created_at = parse_time(&created_raw)?;
    let updated_at = parse_time(&updated_raw)?;
    Ok(Host {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        address: row.try_get("address").map_err(storage_err)?,
        port: row.try_get::<i64, _>("port").map_err(storage_err)? as u16,
        username: row.try_get("username").map_err(storage_err)?,
        auth,
        tags,
        managed_by: row.try_get::<Option<String>, _>("managed_by").map_err(storage_err)?,
        cloud_account_id: row
            .try_get::<Option<String>, _>("cloud_account_id")
            .map_err(storage_err)?,
        cloud_provider: row
            .try_get::<Option<String>, _>("cloud_provider")
            .map_err(storage_err)?,
        cloud_instance_id: row
            .try_get::<Option<String>, _>("cloud_instance_id")
            .map_err(storage_err)?,
        created_at,
        updated_at,
    })
}

fn parse_time(raw: &str) -> Result<DateTime<Utc>, PortError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| PortError::Storage(format!("parse timestamp '{raw}': {e}")))
}

#[async_trait]
impl HostRepository for SqliteStore {
    async fn list(&self) -> Result<Vec<Host>, PortError> {
        let rows = sqlx::query("SELECT * FROM hosts ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_host).collect()
    }

    async fn get(&self, id: &str) -> Result<Option<Host>, PortError> {
        let row = sqlx::query("SELECT * FROM hosts WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_host).transpose()
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Host>, PortError> {
        let row = sqlx::query("SELECT * FROM hosts WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_host).transpose()
    }

    async fn save(&self, host: &Host) -> Result<(), PortError> {
        let auth_json = serde_json::to_string(&host.auth)
            .map_err(|e| PortError::Storage(format!("encode host auth: {e}")))?;
        let tags_json = serde_json::to_string(&host.tags)
            .map_err(|e| PortError::Storage(format!("encode host tags: {e}")))?;
        sqlx::query(
            "INSERT INTO hosts (id, name, address, port, username, auth_json, tags_json,
                managed_by, cloud_account_id, cloud_provider, cloud_instance_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                address = excluded.address,
                port = excluded.port,
                username = excluded.username,
                auth_json = excluded.auth_json,
                tags_json = excluded.tags_json,
                managed_by = excluded.managed_by,
                cloud_account_id = excluded.cloud_account_id,
                cloud_provider = excluded.cloud_provider,
                cloud_instance_id = excluded.cloud_instance_id,
                updated_at = excluded.updated_at",
        )
        .bind(&host.id)
        .bind(&host.name)
        .bind(&host.address)
        .bind(host.port as i64)
        .bind(&host.username)
        .bind(&auth_json)
        .bind(&tags_json)
        .bind(&host.managed_by)
        .bind(&host.cloud_account_id)
        .bind(&host.cloud_provider)
        .bind(&host.cloud_instance_id)
        .bind(host.created_at.to_rfc3339())
        .bind(host.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn delete(&self, id: &str) -> Result<bool, PortError> {
        let result = sqlx::query("DELETE FROM hosts WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }
}

#[async_trait]
impl KnownHostsStore for SqliteStore {
    async fn get_fingerprint(&self, host: &str, port: u16) -> Result<Option<String>, PortError> {
        let row = sqlx::query("SELECT fingerprint FROM known_hosts WHERE host = ? AND port = ?")
            .bind(host)
            .bind(port as i64)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        match row {
            Some(row) => Ok(Some(row.try_get("fingerprint").map_err(storage_err)?)),
            None => Ok(None),
        }
    }

    async fn save_fingerprint(
        &self,
        host: &str,
        port: u16,
        fingerprint: &str,
    ) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO known_hosts (host, port, fingerprint, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(host, port) DO UPDATE SET
                fingerprint = excluded.fingerprint,
                updated_at = excluded.updated_at",
        )
        .bind(host)
        .bind(port as i64)
        .bind(fingerprint)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<KnownHost>, PortError> {
        let rows = sqlx::query("SELECT host, port, fingerprint, updated_at FROM known_hosts ORDER BY host, port")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        let mut result = Vec::with_capacity(rows.len());
        for row in &rows {
            let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
            result.push(KnownHost {
                host: row.try_get("host").map_err(storage_err)?,
                port: row.try_get::<i64, _>("port").map_err(storage_err)? as u16,
                fingerprint: row.try_get("fingerprint").map_err(storage_err)?,
                updated_at: parse_time(&updated_raw)?,
            });
        }
        Ok(result)
    }

    async fn delete(&self, host: &str, port: u16) -> Result<bool, PortError> {
        let result = sqlx::query("DELETE FROM known_hosts WHERE host = ? AND port = ?")
            .bind(host)
            .bind(port as i64)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }
}


fn row_to_account(row: &sqlx::sqlite::SqliteRow) -> Result<CloudAccount, PortError> {
    let regions_raw: String = row.try_get("regions_json").map_err(storage_err)?;
    let regions: Vec<String> = serde_json::from_str(&regions_raw)
        .map_err(|e| PortError::Storage(format!("decode account regions: {e}")))?;
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
    Ok(CloudAccount {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        provider: row.try_get("provider").map_err(storage_err)?,
        access_key_id: row.try_get("access_key_id").map_err(storage_err)?,
        regions,
        created_at: parse_time(&created_raw)?,
        updated_at: parse_time(&updated_raw)?,
    })
}

fn row_to_instance(row: &sqlx::sqlite::SqliteRow) -> Result<CloudInstance, PortError> {    let tags_raw: String = row.try_get("tags_json").map_err(storage_err)?;
    let tags = serde_json::from_str(&tags_raw)
        .map_err(|e| PortError::Storage(format!("decode instance tags: {e}")))?;
    let fetched_raw: String = row.try_get("fetched_at").map_err(storage_err)?;
    Ok(CloudInstance {
        provider: row.try_get("provider").map_err(storage_err)?,
        account_id: row.try_get("account_id").map_err(storage_err)?,
        instance_id: row.try_get("instance_id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        region: row.try_get("region").map_err(storage_err)?,
        zone: row.try_get("zone").map_err(storage_err)?,
        instance_type: row.try_get("instance_type").map_err(storage_err)?,
        status: row.try_get("status").map_err(storage_err)?,
        public_ip: row.try_get("public_ip").map_err(storage_err)?,
        private_ip: row.try_get("private_ip").map_err(storage_err)?,
        os_name: row.try_get("os_name").map_err(storage_err)?,
        tags,
        fetched_at: parse_time(&fetched_raw)?,
    })
}

fn row_to_resource(row: &sqlx::sqlite::SqliteRow) -> Result<CloudResource, PortError> {
    let data_raw: String = row.try_get("data_json").map_err(storage_err)?;
    let data: serde_json::Value = serde_json::from_str(&data_raw)
        .map_err(|e| PortError::Storage(format!("decode resource data: {e}")))?;
    let fetched_raw: String = row.try_get("fetched_at").map_err(storage_err)?;
    Ok(CloudResource {
        provider: row.try_get("provider").map_err(storage_err)?,
        account_id: row.try_get("account_id").map_err(storage_err)?,
        resource_type: row.try_get("resource_type").map_err(storage_err)?,
        resource_id: row.try_get("resource_id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        region: row.try_get("region").map_err(storage_err)?,
        status: row.try_get("status").map_err(storage_err)?,
        data,
        fetched_at: parse_time(&fetched_raw)?,
    })
}

#[async_trait]
impl CloudStore for SqliteStore {
    async fn list_accounts(&self) -> Result<Vec<CloudAccount>, PortError> {
        let rows = sqlx::query("SELECT * FROM cloud_accounts ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_account).collect()
    }

    async fn get_account(&self, id: &str) -> Result<Option<CloudAccount>, PortError> {
        let row = sqlx::query("SELECT * FROM cloud_accounts WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_account).transpose()
    }

    async fn find_account_by_name(&self, name: &str) -> Result<Option<CloudAccount>, PortError> {
        let row = sqlx::query("SELECT * FROM cloud_accounts WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_account).transpose()
    }

    async fn save_account(&self, account: &CloudAccount) -> Result<(), PortError> {
        let regions_json = serde_json::to_string(&account.regions)
            .map_err(|e| PortError::Storage(format!("encode account regions: {e}")))?;
        sqlx::query(
            "INSERT INTO cloud_accounts (id, name, provider, access_key_id, regions_json, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                provider = excluded.provider,
                access_key_id = excluded.access_key_id,
                regions_json = excluded.regions_json,
                updated_at = excluded.updated_at",
        )
        .bind(&account.id)
        .bind(&account.name)
        .bind(&account.provider)
        .bind(&account.access_key_id)
        .bind(&regions_json)
        .bind(account.created_at.to_rfc3339())
        .bind(account.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn delete_account(&self, id: &str) -> Result<bool, PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_instances WHERE account_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_costs WHERE account_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_resources WHERE account_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_finance_cache WHERE account_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        let result = sqlx::query("DELETE FROM cloud_accounts WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        tx.commit().await.map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn replace_instances(
        &self,
        account_id: &str,
        instances: &[CloudInstance],
    ) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_instances WHERE account_id = ?")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        for instance in instances {
            let tags_json = serde_json::to_string(&instance.tags)
                .map_err(|e| PortError::Storage(format!("encode instance tags: {e}")))?;
            sqlx::query(
                "INSERT OR REPLACE INTO cloud_instances
                 (account_id, provider, instance_id, name, region, zone, instance_type, status,
                  public_ip, private_ip, os_name, tags_json, fetched_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&instance.account_id)
            .bind(&instance.provider)
            .bind(&instance.instance_id)
            .bind(&instance.name)
            .bind(&instance.region)
            .bind(&instance.zone)
            .bind(&instance.instance_type)
            .bind(&instance.status)
            .bind(&instance.public_ip)
            .bind(&instance.private_ip)
            .bind(&instance.os_name)
            .bind(&tags_json)
            .bind(instance.fetched_at.to_rfc3339())
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        }
        tx.commit().await.map_err(storage_err)?;
        Ok(())
    }

    async fn list_instances(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<CloudInstance>, PortError> {
        let rows = match account_id {
            Some(account_id) => {
                sqlx::query("SELECT * FROM cloud_instances WHERE account_id = ? ORDER BY name")
                    .bind(account_id)
                    .fetch_all(&self.pool)
                    .await
            }
            None => {
                sqlx::query("SELECT * FROM cloud_instances ORDER BY account_id, name")
                    .fetch_all(&self.pool)
                    .await
            }
        }
        .map_err(storage_err)?;
        rows.iter().map(row_to_instance).collect()
    }

    async fn replace_resources(
        &self,
        account_id: &str,
        resources: &[CloudResource],
    ) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM cloud_resources WHERE account_id = ?")
            .bind(account_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        for resource in resources {
            let data_json = serde_json::to_string(&resource.data)
                .map_err(|e| PortError::Storage(format!("encode resource data: {e}")))?;
            sqlx::query(
                "INSERT OR REPLACE INTO cloud_resources
                 (account_id, provider, resource_type, resource_id, name, region, status, data_json, fetched_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&resource.account_id)
            .bind(&resource.provider)
            .bind(&resource.resource_type)
            .bind(&resource.resource_id)
            .bind(&resource.name)
            .bind(&resource.region)
            .bind(&resource.status)
            .bind(&data_json)
            .bind(resource.fetched_at.to_rfc3339())
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        }
        tx.commit().await.map_err(storage_err)?;
        Ok(())
    }

    async fn list_resources(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<CloudResource>, PortError> {
        let rows = match account_id {
            Some(account_id) => {
                sqlx::query(
                    "SELECT * FROM cloud_resources WHERE account_id = ? ORDER BY resource_type, name",
                )
                .bind(account_id)
                .fetch_all(&self.pool)
                .await
            }
            None => {
                sqlx::query("SELECT * FROM cloud_resources ORDER BY account_id, resource_type, name")
                    .fetch_all(&self.pool)
                    .await
            }
        }
        .map_err(storage_err)?;
        rows.iter().map(row_to_resource).collect()
    }

    async fn save_cost(
        &self,
        account_id: &str,
        cost: &CloudCostRecord,
    ) -> Result<(), PortError> {
        let by_product_json = serde_json::to_string(&cost.by_product)
            .map_err(|e| PortError::Storage(format!("encode cost items: {e}")))?;
        sqlx::query(
            "INSERT INTO cloud_costs (account_id, provider, period, currency, total, by_product_json, fetched_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(account_id, period) DO UPDATE SET
                provider = excluded.provider,
                currency = excluded.currency,
                total = excluded.total,
                by_product_json = excluded.by_product_json,
                fetched_at = excluded.fetched_at",
        )
        .bind(account_id)
        .bind(&cost.provider)
        .bind(&cost.period)
        .bind(&cost.currency)
        .bind(cost.total)
        .bind(&by_product_json)
        .bind(cost.fetched_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn get_cost(
        &self,
        account_id: &str,
        period: &str,
    ) -> Result<Option<CloudCostRecord>, PortError> {
        let row = sqlx::query("SELECT * FROM cloud_costs WHERE account_id = ? AND period = ?")
            .bind(account_id)
            .bind(period)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        match row {
            None => Ok(None),
            Some(row) => {
                let items_raw: String = row.try_get("by_product_json").map_err(storage_err)?;
                let by_product: Vec<CloudCostItem> = serde_json::from_str(&items_raw)
                    .map_err(|e| PortError::Storage(format!("decode cost items: {e}")))?;
                let fetched_raw: String = row.try_get("fetched_at").map_err(storage_err)?;
                Ok(Some(CloudCostRecord {
                    account_id: row.try_get("account_id").map_err(storage_err)?,
                    provider: row.try_get("provider").map_err(storage_err)?,
                    period: row.try_get("period").map_err(storage_err)?,
                    currency: row.try_get("currency").map_err(storage_err)?,
                    total: row.try_get("total").map_err(storage_err)?,
                    by_product,
                    fetched_at: parse_time(&fetched_raw)?,
                }))
            }
        }
    }

    async fn save_finance_overview(
        &self,
        account_id: &str,
        overview: &CloudFinanceOverview,
    ) -> Result<(), PortError> {
        let payload = serde_json::to_string(overview)
            .map_err(|e| PortError::Storage(format!("encode finance overview: {e}")))?;
        sqlx::query(
            "INSERT INTO cloud_finance_cache (account_id, payload_json, fetched_at)
             VALUES (?, ?, ?)
             ON CONFLICT(account_id) DO UPDATE SET
                payload_json = excluded.payload_json,
                fetched_at = excluded.fetched_at",
        )
        .bind(account_id)
        .bind(&payload)
        .bind(overview.fetched_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn get_finance_overview(
        &self,
        account_id: &str,
    ) -> Result<Option<CloudFinanceOverview>, PortError> {
        let row = sqlx::query("SELECT payload_json FROM cloud_finance_cache WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        match row {
            None => Ok(None),
            Some(row) => {
                let raw: String = row.try_get("payload_json").map_err(storage_err)?;
                match serde_json::from_str::<CloudFinanceOverview>(&raw) {
                    Ok(overview) if overview.schema_version >= 3 => Ok(Some(overview)),
                    // Stale cache from an older schema: treat as a cache miss
                    // and let the caller refresh from the provider.
                    _ => Ok(None),
                }
            }
        }
    }
}


fn row_to_registry_source(row: &sqlx::sqlite::SqliteRow) -> Result<RegistrySource, PortError> {
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
    Ok(RegistrySource {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        provider: row.try_get("provider").map_err(storage_err)?,
        server_url: row.try_get("server_url").map_err(storage_err)?,
        username: row.try_get("username").map_err(storage_err)?,
        created_at: parse_time(&created_raw)?,
        updated_at: parse_time(&updated_raw)?,
    })
}

fn row_to_registry_config(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<RegistryConfig, PortError> {
    let fetched_raw: String = row.try_get("fetched_at").map_err(storage_err)?;
    Ok(RegistryConfig {
        registry_id: row.try_get("registry_id").map_err(storage_err)?,
        namespace: row.try_get("namespace").map_err(storage_err)?,
        group: row.try_get("group_name").map_err(storage_err)?,
        data_id: row.try_get("data_id").map_err(storage_err)?,
        config_type: row.try_get("config_type").map_err(storage_err)?,
        app_name: row.try_get("app_name").map_err(storage_err)?,
        description: row.try_get("description").map_err(storage_err)?,
        content: row.try_get("content").map_err(storage_err)?,
        md5: row.try_get("md5").map_err(storage_err)?,
        fetched_at: parse_time(&fetched_raw)?,
    })
}

fn row_to_service_instance(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<ServiceInstance, PortError> {
    let metadata_raw: String = row.try_get("metadata_json").map_err(storage_err)?;
    let metadata = serde_json::from_str(&metadata_raw)
        .map_err(|e| PortError::Storage(format!("decode instance metadata: {e}")))?;
    let fetched_raw: String = row.try_get("fetched_at").map_err(storage_err)?;
    let healthy_int: i64 = row.try_get("healthy").map_err(storage_err)?;
    let enabled_int: i64 = row.try_get("enabled").map_err(storage_err)?;
    Ok(ServiceInstance {
        registry_id: row.try_get("registry_id").map_err(storage_err)?,
        namespace: row.try_get("namespace").map_err(storage_err)?,
        group: row.try_get("group_name").map_err(storage_err)?,
        service: row.try_get("service").map_err(storage_err)?,
        ip: row.try_get("ip").map_err(storage_err)?,
        port: row.try_get::<i64, _>("port").map_err(storage_err)? as u16,
        healthy: healthy_int != 0,
        enabled: enabled_int != 0,
        weight: row.try_get("weight").map_err(storage_err)?,
        cluster: row.try_get("cluster").map_err(storage_err)?,
        metadata,
        fetched_at: parse_time(&fetched_raw)?,
    })
}

#[async_trait]
impl RegistryStore for SqliteStore {
    async fn list_sources(&self) -> Result<Vec<RegistrySource>, PortError> {
        let rows = sqlx::query("SELECT * FROM registry_sources ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_registry_source).collect()
    }

    async fn get_source(&self, id: &str) -> Result<Option<RegistrySource>, PortError> {
        let row = sqlx::query("SELECT * FROM registry_sources WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_registry_source).transpose()
    }

    async fn find_source_by_name(&self, name: &str) -> Result<Option<RegistrySource>, PortError> {
        let row = sqlx::query("SELECT * FROM registry_sources WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_registry_source).transpose()
    }

    async fn save_source(&self, source: &RegistrySource) -> Result<(), PortError> {
        // `namespace` and `group_name` are legacy NOT NULL columns kept for
        // database compatibility; a source is now a pure connection and both
        // are discovered from Nacos during sync.
        sqlx::query(
            "INSERT INTO registry_sources
                (id, name, provider, server_url, namespace, group_name, username, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                provider = excluded.provider,
                server_url = excluded.server_url,
                namespace = excluded.namespace,
                group_name = excluded.group_name,
                username = excluded.username,
                updated_at = excluded.updated_at",
        )
        .bind(&source.id)
        .bind(&source.name)
        .bind(&source.provider)
        .bind(&source.server_url)
        .bind("")
        .bind("")
        .bind(&source.username)
        .bind(source.created_at.to_rfc3339())
        .bind(source.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn delete_source(&self, id: &str) -> Result<bool, PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM registry_service_instances WHERE registry_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM registry_configs WHERE registry_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        let result = sqlx::query("DELETE FROM registry_sources WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        tx.commit().await.map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn replace_instances(
        &self,
        registry_id: &str,
        instances: &[ServiceInstance],
    ) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM registry_service_instances WHERE registry_id = ?")
            .bind(registry_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        for instance in instances {
            let metadata_json = serde_json::to_string(&instance.metadata)
                .map_err(|e| PortError::Storage(format!("encode instance metadata: {e}")))?;
            sqlx::query(
                "INSERT OR REPLACE INTO registry_service_instances
                 (registry_id, namespace, group_name, service, ip, port, healthy, enabled, weight, cluster, metadata_json, fetched_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&instance.registry_id)
            .bind(&instance.namespace)
            .bind(&instance.group)
            .bind(&instance.service)
            .bind(&instance.ip)
            .bind(instance.port as i64)
            .bind(if instance.healthy { 1i64 } else { 0i64 })
            .bind(if instance.enabled { 1i64 } else { 0i64 })
            .bind(instance.weight)
            .bind(&instance.cluster)
            .bind(&metadata_json)
            .bind(instance.fetched_at.to_rfc3339())
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        }
        tx.commit().await.map_err(storage_err)?;
        Ok(())
    }

    async fn list_instances(
        &self,
        registry_id: Option<&str>,
    ) -> Result<Vec<ServiceInstance>, PortError> {
        let rows = match registry_id {
            Some(id) => {
                sqlx::query(
                    "SELECT * FROM registry_service_instances WHERE registry_id = ? ORDER BY service, ip, port",
                )
                .bind(id)
                .fetch_all(&self.pool)
                .await
            }
            None => {
                sqlx::query(
                    "SELECT * FROM registry_service_instances ORDER BY registry_id, service, ip, port",
                )
                .fetch_all(&self.pool)
                .await
            }
        }
        .map_err(storage_err)?;
        rows.iter().map(row_to_service_instance).collect()
    }

    async fn replace_configs(
        &self,
        registry_id: &str,
        configs: &[RegistryConfig],
    ) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM registry_configs WHERE registry_id = ?")
            .bind(registry_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        for config in configs {
            sqlx::query(
                "INSERT OR REPLACE INTO registry_configs
                 (registry_id, namespace, group_name, data_id, config_type, app_name, description, content, md5, fetched_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&config.registry_id)
            .bind(&config.namespace)
            .bind(&config.group)
            .bind(&config.data_id)
            .bind(&config.config_type)
            .bind(&config.app_name)
            .bind(&config.description)
            .bind(&config.content)
            .bind(&config.md5)
            .bind(config.fetched_at.to_rfc3339())
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        }
        tx.commit().await.map_err(storage_err)?;
        Ok(())
    }

    async fn list_configs(
        &self,
        registry_id: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<Vec<RegistryConfig>, PortError> {
        let rows = match (registry_id, namespace) {
            (Some(id), Some(ns)) => {
                sqlx::query("SELECT * FROM registry_configs WHERE registry_id = ? AND namespace = ? ORDER BY namespace, group_name, data_id")
                    .bind(id)
                    .bind(ns)
                    .fetch_all(&self.pool)
                    .await
            }
            (Some(id), None) => {
                sqlx::query("SELECT * FROM registry_configs WHERE registry_id = ? ORDER BY namespace, group_name, data_id")
                    .bind(id)
                    .fetch_all(&self.pool)
                    .await
            }
            (None, Some(ns)) => {
                sqlx::query("SELECT * FROM registry_configs WHERE namespace = ? ORDER BY registry_id, namespace, group_name, data_id")
                    .bind(ns)
                    .fetch_all(&self.pool)
                    .await
            }
            (None, None) => {
                sqlx::query("SELECT * FROM registry_configs ORDER BY registry_id, namespace, group_name, data_id")
                    .fetch_all(&self.pool)
                    .await
            }
        }
        .map_err(storage_err)?;
        rows.iter().map(row_to_registry_config).collect()
    }
}


fn row_to_channel(row: &sqlx::sqlite::SqliteRow) -> Result<NotificationChannel, PortError> {
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
    let has_secret_int: i64 = row.try_get("has_secret").map_err(storage_err)?;
    Ok(NotificationChannel {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        kind: row.try_get("kind").map_err(storage_err)?,
        url: row.try_get("url").map_err(storage_err)?,
        has_secret: has_secret_int != 0,
        created_at: parse_time(&created_raw)?,
        updated_at: parse_time(&updated_raw)?,
    })
}

fn row_to_rule(row: &sqlx::sqlite::SqliteRow) -> Result<AlertRule, PortError> {
    let event_types_raw: String = row.try_get("event_types_json").map_err(storage_err)?;
    let channel_ids_raw: String = row.try_get("channel_ids_json").map_err(storage_err)?;
    let event_types = serde_json::from_str(&event_types_raw)
        .map_err(|e| PortError::Storage(format!("decode rule event types: {e}")))?;
    let channel_ids = serde_json::from_str(&channel_ids_raw)
        .map_err(|e| PortError::Storage(format!("decode rule channel ids: {e}")))?;
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    let updated_raw: String = row.try_get("updated_at").map_err(storage_err)?;
    let enabled_int: i64 = row.try_get("enabled").map_err(storage_err)?;
    let cooldown: i64 = row.try_get("cooldown_seconds").map_err(storage_err)?;
    Ok(AlertRule {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        event_types,
        channel_ids,
        cooldown_seconds: cooldown.max(0) as u64,
        enabled: enabled_int != 0,
        created_at: parse_time(&created_raw)?,
        updated_at: parse_time(&updated_raw)?,
    })
}

fn row_to_alert(row: &sqlx::sqlite::SqliteRow) -> Result<AlertRecord, PortError> {
    let deliveries_raw: String = row.try_get("deliveries_json").map_err(storage_err)?;
    let deliveries: Vec<AlertDelivery> = serde_json::from_str(&deliveries_raw)
        .map_err(|e| PortError::Storage(format!("decode alert deliveries: {e}")))?;
    let created_raw: String = row.try_get("created_at").map_err(storage_err)?;
    Ok(AlertRecord {
        id: row.try_get("id").map_err(storage_err)?,
        rule_id: row.try_get("rule_id").map_err(storage_err)?,
        rule_name: row.try_get("rule_name").map_err(storage_err)?,
        event_type: row.try_get("event_type").map_err(storage_err)?,
        severity: row.try_get("severity").map_err(storage_err)?,
        title: row.try_get("title").map_err(storage_err)?,
        message: row.try_get("message").map_err(storage_err)?,
        dedup_key: row.try_get("dedup_key").map_err(storage_err)?,
        deliveries,
        created_at: parse_time(&created_raw)?,
    })
}

#[async_trait]
impl AlertStore for SqliteStore {
    async fn list_channels(&self) -> Result<Vec<NotificationChannel>, PortError> {
        let rows = sqlx::query("SELECT * FROM notification_channels ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_channel).collect()
    }

    async fn get_channel(&self, id: &str) -> Result<Option<NotificationChannel>, PortError> {
        let row = sqlx::query("SELECT * FROM notification_channels WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_channel).transpose()
    }

    async fn find_channel_by_name(&self, name: &str) -> Result<Option<NotificationChannel>, PortError> {
        let row = sqlx::query("SELECT * FROM notification_channels WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_channel).transpose()
    }

    async fn save_channel(&self, channel: &NotificationChannel) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO notification_channels (id, name, kind, url, has_secret, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                url = excluded.url,
                has_secret = excluded.has_secret,
                updated_at = excluded.updated_at",
        )
        .bind(&channel.id)
        .bind(&channel.name)
        .bind(&channel.kind)
        .bind(&channel.url)
        .bind(if channel.has_secret { 1i64 } else { 0i64 })
        .bind(channel.created_at.to_rfc3339())
        .bind(channel.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn delete_channel(&self, id: &str) -> Result<bool, PortError> {
        let result = sqlx::query("DELETE FROM notification_channels WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn list_rules(&self) -> Result<Vec<AlertRule>, PortError> {
        let rows = sqlx::query("SELECT * FROM alert_rules ORDER BY name")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_rule).collect()
    }

    async fn get_rule(&self, id: &str) -> Result<Option<AlertRule>, PortError> {
        let row = sqlx::query("SELECT * FROM alert_rules WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_rule).transpose()
    }

    async fn find_rule_by_name(&self, name: &str) -> Result<Option<AlertRule>, PortError> {
        let row = sqlx::query("SELECT * FROM alert_rules WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_rule).transpose()
    }

    async fn save_rule(&self, rule: &AlertRule) -> Result<(), PortError> {
        let event_types_json = serde_json::to_string(&rule.event_types)
            .map_err(|e| PortError::Storage(format!("encode rule event types: {e}")))?;
        let channel_ids_json = serde_json::to_string(&rule.channel_ids)
            .map_err(|e| PortError::Storage(format!("encode rule channel ids: {e}")))?;
        sqlx::query(
            "INSERT INTO alert_rules (id, name, event_types_json, channel_ids_json, cooldown_seconds, enabled, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                event_types_json = excluded.event_types_json,
                channel_ids_json = excluded.channel_ids_json,
                cooldown_seconds = excluded.cooldown_seconds,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
        )
        .bind(&rule.id)
        .bind(&rule.name)
        .bind(&event_types_json)
        .bind(&channel_ids_json)
        .bind(rule.cooldown_seconds as i64)
        .bind(if rule.enabled { 1i64 } else { 0i64 })
        .bind(rule.created_at.to_rfc3339())
        .bind(rule.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn delete_rule(&self, id: &str) -> Result<bool, PortError> {
        let result = sqlx::query("DELETE FROM alert_rules WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn save_alert(&self, alert: &AlertRecord) -> Result<(), PortError> {
        let deliveries_json = serde_json::to_string(&alert.deliveries)
            .map_err(|e| PortError::Storage(format!("encode alert deliveries: {e}")))?;
        sqlx::query(
            "INSERT OR REPLACE INTO alerts
             (id, rule_id, rule_name, event_type, severity, title, message, dedup_key, deliveries_json, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&alert.id)
        .bind(&alert.rule_id)
        .bind(&alert.rule_name)
        .bind(&alert.event_type)
        .bind(&alert.severity)
        .bind(&alert.title)
        .bind(&alert.message)
        .bind(&alert.dedup_key)
        .bind(&deliveries_json)
        .bind(alert.created_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list_alerts(&self, limit: usize) -> Result<Vec<AlertRecord>, PortError> {
        let limit = limit.clamp(1, 1000) as i64;
        let rows = sqlx::query("SELECT * FROM alerts ORDER BY created_at DESC, rowid DESC LIMIT ?")
            .bind(limit)
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_alert).collect()
    }

    async fn get_cooldown(
        &self,
        rule_id: &str,
        dedup_key: &str,
    ) -> Result<Option<DateTime<Utc>>, PortError> {
        let row = sqlx::query("SELECT last_sent_at FROM alert_cooldowns WHERE rule_id = ? AND dedup_key = ?")
            .bind(rule_id)
            .bind(dedup_key)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        match row {
            Some(row) => {
                let raw: String = row.try_get("last_sent_at").map_err(storage_err)?;
                Ok(Some(parse_time(&raw)?))
            }
            None => Ok(None),
        }
    }

    async fn set_cooldown(
        &self,
        rule_id: &str,
        dedup_key: &str,
        at: DateTime<Utc>,
    ) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO alert_cooldowns (rule_id, dedup_key, last_sent_at)
             VALUES (?, ?, ?)
             ON CONFLICT(rule_id, dedup_key) DO UPDATE SET last_sent_at = excluded.last_sent_at",
        )
        .bind(rule_id)
        .bind(dedup_key)
        .bind(at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Message center persistence
// ---------------------------------------------------------------------------

fn row_to_message(row: &sqlx::sqlite::SqliteRow) -> Result<MessageRecord, PortError> {
    let level_raw: String = row.try_get("level").map_err(storage_err)?;
    let actions_raw: String = row.try_get("actions_json").map_err(storage_err)?;
    let actions: Vec<MessageActionMeta> = serde_json::from_str(&actions_raw)
        .map_err(|e| PortError::Storage(format!("decode message actions: {e}")))?;
    Ok(MessageRecord {
        id: row.try_get("id").map_err(storage_err)?,
        key: row.try_get("dedup_key").map_err(storage_err)?,
        level: MessageLevel::parse(&level_raw),
        title: row.try_get("title").map_err(storage_err)?,
        summary: row.try_get("summary").map_err(storage_err)?,
        content: row.try_get("content").map_err(storage_err)?,
        page: row.try_get("page").map_err(storage_err)?,
        page_id: row.try_get("page_id").map_err(storage_err)?,
        created_at: row.try_get("created_at").map_err(storage_err)?,
        read: row.try_get::<i64, _>("is_read").map_err(storage_err)? != 0,
        muteable: row.try_get::<i64, _>("muteable").map_err(storage_err)? != 0,
        interactive: row.try_get::<i64, _>("interactive").map_err(storage_err)? != 0,
        actions,
    })
}

fn message_filter_clause(filter: MessageFilter) -> &'static str {
    match filter {
        MessageFilter::All => "",
        MessageFilter::Unread => " WHERE is_read = 0",
        MessageFilter::Interactive => " WHERE interactive = 1",
    }
}

#[async_trait]
impl MessageStore for SqliteStore {
    async fn upsert_message(&self, message: &MessageRecord) -> Result<(), PortError> {
        let actions_json = serde_json::to_string(&message.actions)
            .map_err(|e| PortError::Storage(format!("encode message actions: {e}")))?;
        sqlx::query(
            "INSERT INTO messages (
                id, dedup_key, level, title, summary, content, page, page_id,
                created_at, is_read, muteable, interactive, actions_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                dedup_key = excluded.dedup_key,
                level = excluded.level,
                title = excluded.title,
                summary = excluded.summary,
                content = excluded.content,
                page = excluded.page,
                page_id = excluded.page_id,
                created_at = excluded.created_at,
                is_read = excluded.is_read,
                muteable = excluded.muteable,
                interactive = excluded.interactive,
                actions_json = excluded.actions_json",
        )
        .bind(&message.id)
        .bind(&message.key)
        .bind(message.level.as_str())
        .bind(&message.title)
        .bind(&message.summary)
        .bind(&message.content)
        .bind(&message.page)
        .bind(&message.page_id)
        .bind(message.created_at)
        .bind(i64::from(message.read))
        .bind(i64::from(message.muteable))
        .bind(i64::from(message.interactive))
        .bind(&actions_json)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn get_message(&self, id: &str) -> Result<Option<MessageRecord>, PortError> {
        let row = sqlx::query("SELECT * FROM messages WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_message).transpose()
    }

    async fn set_message_read(&self, id: &str, read: bool) -> Result<bool, PortError> {
        let result = sqlx::query("UPDATE messages SET is_read = ? WHERE id = ?")
            .bind(i64::from(read))
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn mark_all_messages_read(&self) -> Result<u64, PortError> {
        let result = sqlx::query("UPDATE messages SET is_read = 1 WHERE is_read = 0")
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected())
    }

    async fn mark_messages_by_key_read(&self, key: &str) -> Result<u64, PortError> {
        let result = sqlx::query("UPDATE messages SET is_read = 1 WHERE dedup_key = ?")
            .bind(key)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected())
    }

    async fn delete_message(&self, id: &str) -> Result<bool, PortError> {
        let result = sqlx::query("DELETE FROM messages WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }

    async fn clear_read_messages(&self) -> Result<u64, PortError> {
        let result = sqlx::query("DELETE FROM messages WHERE is_read = 1")
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected())
    }

    async fn count_messages(&self, filter: MessageFilter) -> Result<u64, PortError> {
        let sql = format!("SELECT COUNT(*) AS c FROM messages{}", message_filter_clause(filter));
        let row = sqlx::query(&sql)
            .fetch_one(&self.pool)
            .await
            .map_err(storage_err)?;
        let count: i64 = row.try_get("c").map_err(storage_err)?;
        Ok(count.max(0) as u64)
    }

    async fn message_counts(&self) -> Result<MessageCounts, PortError> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS total,
                    COALESCE(SUM(CASE WHEN is_read = 0 THEN 1 ELSE 0 END), 0) AS unread,
                    COALESCE(SUM(CASE WHEN interactive = 1 THEN 1 ELSE 0 END), 0) AS interactive
             FROM messages",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(MessageCounts {
            total: row.try_get::<i64, _>("total").map_err(storage_err)?.max(0) as u64,
            unread: row.try_get::<i64, _>("unread").map_err(storage_err)?.max(0) as u64,
            interactive: row
                .try_get::<i64, _>("interactive")
                .map_err(storage_err)?
                .max(0) as u64,
        })
    }

    async fn list_messages(
        &self,
        filter: MessageFilter,
        offset: u64,
        limit: u64,
    ) -> Result<Vec<MessageRecord>, PortError> {
        let sql = format!(
            "SELECT * FROM messages{} ORDER BY created_at DESC, rowid DESC LIMIT ? OFFSET ?",
            message_filter_clause(filter)
        );
        let rows = sqlx::query(&sql)
            .bind(limit as i64)
            .bind(offset as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_message).collect()
    }
}

fn row_to_approval(row: &sqlx::sqlite::SqliteRow) -> Result<ApprovalRequest, PortError> {
    Ok(ApprovalRequest {
        id: row.try_get("id").map_err(storage_err)?,
        kind: row.try_get("kind").map_err(storage_err)?,
        target: row.try_get("target").map_err(storage_err)?,
        command: row.try_get("command").map_err(storage_err)?,
        rule_id: row.try_get("rule_id").map_err(storage_err)?,
        reason: row.try_get("reason").map_err(storage_err)?,
        status: row.try_get("status").map_err(storage_err)?,
        created_at: row.try_get("created_at").map_err(storage_err)?,
        expires_at: row.try_get("expires_at").map_err(storage_err)?,
        decided_at: row.try_get("decided_at").map_err(storage_err)?,
        decided_via: row.try_get("decided_via").map_err(storage_err)?,
        consumed_at: row.try_get("consumed_at").map_err(storage_err)?,
    })
}

#[async_trait]
impl ApprovalStore for SqliteStore {
    async fn insert_approval(&self, request: &ApprovalRequest) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO approvals (id, kind, target, command, rule_id, reason, status,
                created_at, expires_at, decided_at, decided_via, consumed_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&request.id)
        .bind(&request.kind)
        .bind(&request.target)
        .bind(&request.command)
        .bind(&request.rule_id)
        .bind(&request.reason)
        .bind(&request.status)
        .bind(request.created_at)
        .bind(request.expires_at)
        .bind(request.decided_at)
        .bind(&request.decided_via)
        .bind(request.consumed_at)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn get_approval(&self, id: &str) -> Result<Option<ApprovalRequest>, PortError> {
        let row = sqlx::query("SELECT * FROM approvals WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(storage_err)?;
        row.as_ref().map(row_to_approval).transpose()
    }

    async fn list_approvals(
        &self,
        pending_only: bool,
        limit: u32,
    ) -> Result<Vec<ApprovalRequest>, PortError> {
        let rows = if pending_only {
            let now = Utc::now().timestamp_millis();
            sqlx::query(
                "SELECT * FROM approvals
                 WHERE status = 'pending' AND expires_at > ?
                 ORDER BY created_at DESC LIMIT ?",
            )
            .bind(now)
            .bind(limit as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?
        } else {
            sqlx::query("SELECT * FROM approvals ORDER BY created_at DESC LIMIT ?")
                .bind(limit as i64)
                .fetch_all(&self.pool)
                .await
                .map_err(storage_err)?
        };
        rows.iter().map(row_to_approval).collect()
    }

    async fn decide_approval(
        &self,
        id: &str,
        approve: bool,
        via: &str,
        now_ms: i64,
    ) -> Result<Option<ApprovalRequest>, PortError> {
        let status = if approve { "approved" } else { "denied" };
        sqlx::query(
            "UPDATE approvals
             SET status = ?, decided_at = ?, decided_via = ?
             WHERE id = ? AND status = 'pending' AND expires_at > ?",
        )
        .bind(status)
        .bind(now_ms)
        .bind(via)
        .bind(id)
        .bind(now_ms)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        self.get_approval(id).await
    }

    async fn consume_approval(
        &self,
        id: &str,
        kind: &str,
        target: &str,
        command: &str,
        rule_id: &str,
        now_ms: i64,
    ) -> Result<bool, PortError> {
        let result = sqlx::query(
            "UPDATE approvals
             SET status = 'consumed', consumed_at = ?
             WHERE id = ? AND status = 'approved' AND consumed_at IS NULL
               AND expires_at > ? AND kind = ? AND target = ? AND command = ? AND rule_id = ?",
        )
        .bind(now_ms)
        .bind(id)
        .bind(now_ms)
        .bind(kind)
        .bind(target)
        .bind(command)
        .bind(rule_id)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(result.rows_affected() > 0)
    }
}

fn row_to_activity(row: &sqlx::sqlite::SqliteRow) -> Result<ActivityRecord, PortError> {
    Ok(ActivityRecord {
        id: row.try_get("id").map_err(storage_err)?,
        ts: row.try_get("ts").map_err(storage_err)?,
        actor: row.try_get("actor").map_err(storage_err)?,
        kind: row.try_get("kind").map_err(storage_err)?,
        target: row.try_get("target").map_err(storage_err)?,
        command: row.try_get("command").map_err(storage_err)?,
        ok: row.try_get::<i64, _>("ok").map_err(storage_err)? != 0,
        exit_code: row.try_get("exit_code").map_err(storage_err)?,
        summary: row.try_get("summary").map_err(storage_err)?,
    })
}

#[async_trait]
impl ActivityStore for SqliteStore {
    async fn append_activity(&self, record: &NewActivity) -> Result<i64, PortError> {
        let result = sqlx::query(
            "INSERT INTO activity (ts, actor, kind, target, command, ok, exit_code, summary)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(record.ts)
        .bind(&record.actor)
        .bind(&record.kind)
        .bind(&record.target)
        .bind(&record.command)
        .bind(if record.ok { 1i64 } else { 0i64 })
        .bind(record.exit_code)
        .bind(&record.summary)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(result.last_insert_rowid())
    }

    async fn list_activity(&self, limit: u32) -> Result<Vec<ActivityRecord>, PortError> {
        let rows = sqlx::query("SELECT * FROM activity ORDER BY ts DESC, id DESC LIMIT ?")
            .bind(limit as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_activity).collect()
    }
}

fn row_to_jenkins_server(row: &sqlx::sqlite::SqliteRow) -> Result<JenkinsServer, PortError> {
    Ok(JenkinsServer {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        url: row.try_get("url").map_err(storage_err)?,
        username: row.try_get("username").map_err(storage_err)?,
        verify_tls: row.try_get::<i64, _>("verify_tls").map_err(storage_err)? != 0,
        created_at: row.try_get("created_at").map_err(storage_err)?,
    })
}

fn row_to_jenkins_job(row: &sqlx::sqlite::SqliteRow) -> Result<JenkinsJob, PortError> {
    Ok(JenkinsJob {
        id: row.try_get("id").map_err(storage_err)?,
        server_id: row.try_get("server_id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        full_name: row.try_get("full_name").map_err(storage_err)?,
        group: row
            .try_get::<Option<String>, _>("group_name")
            .map_err(storage_err)?
            .unwrap_or_default(),
        url: row.try_get("url").map_err(storage_err)?,
        color: row.try_get("color").map_err(storage_err)?,
        service: row.try_get("service").map_err(storage_err)?,
        environment: row.try_get("environment").map_err(storage_err)?,
        last_build_number: row
            .try_get::<Option<i64>, _>("last_build_number")
            .map_err(storage_err)?
            .map(|n| n as u32),
        last_build_result: row.try_get("last_build_result").map_err(storage_err)?,
        last_success_number: row
            .try_get::<Option<i64>, _>("last_success_number")
            .map_err(storage_err)?
            .map(|n| n as u32),
        last_success_time: row.try_get("last_success_time").map_err(storage_err)?,
        last_success_duration_ms: row
            .try_get("last_success_duration_ms")
            .map_err(storage_err)?,
        last_failure_number: row
            .try_get::<Option<i64>, _>("last_failure_number")
            .map_err(storage_err)?
            .map(|n| n as u32),
        last_failure_time: row.try_get("last_failure_time").map_err(storage_err)?,
        last_duration_ms: row.try_get("last_duration_ms").map_err(storage_err)?,
        synced_at: row.try_get("synced_at").map_err(storage_err)?,
    })
}

#[async_trait]
impl JenkinsStore for SqliteStore {
    async fn save_jenkins_server(&self, server: &JenkinsServer) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO jenkins_servers (id, name, url, username, verify_tls, created_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name, url = excluded.url, username = excluded.username,
               verify_tls = excluded.verify_tls",
        )
        .bind(&server.id)
        .bind(&server.name)
        .bind(&server.url)
        .bind(&server.username)
        .bind(if server.verify_tls { 1i64 } else { 0i64 })
        .bind(server.created_at)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list_jenkins_servers(&self) -> Result<Vec<JenkinsServer>, PortError> {
        let rows = sqlx::query("SELECT * FROM jenkins_servers ORDER BY created_at ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_jenkins_server).collect()
    }

    async fn get_jenkins_server(&self, reference: &str) -> Result<Option<JenkinsServer>, PortError> {
        let row = sqlx::query(
            "SELECT * FROM jenkins_servers WHERE id = ? OR lower(name) = lower(?) LIMIT 1",
        )
        .bind(reference)
        .bind(reference)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage_err)?;
        row.as_ref().map(row_to_jenkins_server).transpose()
    }

    async fn remove_jenkins_server(
        &self,
        reference: &str,
    ) -> Result<Option<JenkinsServer>, PortError> {
        let Some(server) = self.get_jenkins_server(reference).await? else {
            return Ok(None);
        };
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM jenkins_jobs WHERE server_id = ?")
            .bind(&server.id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM jenkins_servers WHERE id = ?")
            .bind(&server.id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        tx.commit().await.map_err(storage_err)?;
        Ok(Some(server))
    }

    async fn replace_jenkins_jobs(
        &self,
        server_id: &str,
        jobs: &[JenkinsJob],
    ) -> Result<(), PortError> {
        let mut tx = self.pool.begin().await.map_err(storage_err)?;
        sqlx::query("DELETE FROM jenkins_jobs WHERE server_id = ?")
            .bind(server_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        for job in jobs {
            sqlx::query(
                "INSERT INTO jenkins_jobs (
                    id, server_id, name, full_name, group_name, url, color, service, environment,
                    last_build_number, last_build_result, last_success_number, last_success_time,
                    last_success_duration_ms, last_failure_number, last_failure_time,
                    last_duration_ms, synced_at
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&job.id)
            .bind(&job.server_id)
            .bind(&job.name)
            .bind(&job.full_name)
            .bind(&job.group)
            .bind(&job.url)
            .bind(&job.color)
            .bind(&job.service)
            .bind(&job.environment)
            .bind(job.last_build_number.map(|n| n as i64))
            .bind(&job.last_build_result)
            .bind(job.last_success_number.map(|n| n as i64))
            .bind(job.last_success_time)
            .bind(job.last_success_duration_ms)
            .bind(job.last_failure_number.map(|n| n as i64))
            .bind(job.last_failure_time)
            .bind(job.last_duration_ms)
            .bind(job.synced_at)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
        }
        tx.commit().await.map_err(storage_err)?;
        Ok(())
    }

    async fn list_jenkins_jobs(
        &self,
        server_id: Option<&str>,
    ) -> Result<Vec<JenkinsJob>, PortError> {
        let rows = match server_id {
            Some(id) => {
                sqlx::query(
                    "SELECT * FROM jenkins_jobs WHERE server_id = ? ORDER BY service ASC, environment ASC, name ASC",
                )
                .bind(id)
                .fetch_all(&self.pool)
                .await
                .map_err(storage_err)?
            }
            None => sqlx::query(
                "SELECT * FROM jenkins_jobs ORDER BY service ASC, environment ASC, name ASC",
            )
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?,
        };
        rows.iter().map(row_to_jenkins_job).collect()
    }
}

fn row_to_git_repo(row: &sqlx::sqlite::SqliteRow) -> Result<GitRepo, PortError> {
    Ok(GitRepo {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        path: row.try_get("path").map_err(storage_err)?,
        service: row.try_get("service").map_err(storage_err)?,
        remote: row.try_get("remote").map_err(storage_err)?,
        account_id: row.try_get("account_id").map_err(storage_err)?,
        created_at: row.try_get("created_at").map_err(storage_err)?,
        last_fetch_at: row.try_get("last_fetch_at").map_err(storage_err)?,
        last_fetch_ok: row
            .try_get::<Option<i64>, _>("last_fetch_ok")
            .map_err(storage_err)?
            .map(|v| v != 0),
        last_fetch_error: row.try_get("last_fetch_error").map_err(storage_err)?,
    })
}

#[async_trait]
impl GitRepoStore for SqliteStore {
    async fn save_git_repo(&self, repo: &GitRepo) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO git_repos (
                id, name, path, service, remote, account_id, created_at, last_fetch_at, last_fetch_ok, last_fetch_error
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name, path = excluded.path, service = excluded.service,
               remote = excluded.remote, account_id = excluded.account_id",
        )
        .bind(&repo.id)
        .bind(&repo.name)
        .bind(&repo.path)
        .bind(&repo.service)
        .bind(&repo.remote)
        .bind(&repo.account_id)
        .bind(repo.created_at)
        .bind(repo.last_fetch_at)
        .bind(repo.last_fetch_ok.map(|v| if v { 1i64 } else { 0i64 }))
        .bind(&repo.last_fetch_error)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list_git_repos(&self) -> Result<Vec<GitRepo>, PortError> {
        let rows = sqlx::query("SELECT * FROM git_repos ORDER BY name ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_git_repo).collect()
    }

    async fn get_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError> {
        let row = sqlx::query(
            "SELECT * FROM git_repos WHERE id = ? OR lower(name) = lower(?) OR lower(service) = lower(?) LIMIT 1",
        )
        .bind(reference)
        .bind(reference)
        .bind(reference)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage_err)?;
        row.as_ref().map(row_to_git_repo).transpose()
    }

    async fn remove_git_repo(&self, reference: &str) -> Result<Option<GitRepo>, PortError> {
        let Some(repo) = self.get_git_repo(reference).await? else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM git_repos WHERE id = ?")
            .bind(&repo.id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(Some(repo))
    }

    async fn remove_git_repos_by_account(&self, account_id: &str) -> Result<usize, PortError> {
        let result = sqlx::query("DELETE FROM git_repos WHERE account_id = ?")
            .bind(account_id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(result.rows_affected() as usize)
    }

    async fn update_git_fetch_state(
        &self,
        id: &str,
        fetched_at: i64,
        ok: bool,
        error: Option<&str>,
    ) -> Result<(), PortError> {
        sqlx::query(
            "UPDATE git_repos SET last_fetch_at = ?, last_fetch_ok = ?, last_fetch_error = ? WHERE id = ?",
        )
        .bind(fetched_at)
        .bind(if ok { 1i64 } else { 0i64 })
        .bind(error)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list_git_envs(&self) -> Result<Vec<GitEnvProfile>, PortError> {
        let rows = sqlx::query("SELECT * FROM git_envs ORDER BY created_at ASC, name ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_git_env).collect()
    }

    async fn save_git_env(&self, env: &GitEnvProfile) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO git_envs (id, name, domain, jenkins_env, created_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               domain = excluded.domain,
               jenkins_env = excluded.jenkins_env",
        )
        .bind(&env.id)
        .bind(&env.name)
        .bind(&env.domain)
        .bind(&env.jenkins_env)
        .bind(env.created_at)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn remove_git_env(
        &self,
        reference: &str,
    ) -> Result<Option<GitEnvProfile>, PortError> {
        let row = sqlx::query(
            "SELECT * FROM git_envs WHERE id = ? OR lower(name) = lower(?) LIMIT 1",
        )
        .bind(reference)
        .bind(reference)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage_err)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let env = row_to_git_env(&row)?;
        sqlx::query("DELETE FROM git_envs WHERE id = ?")
            .bind(&env.id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        sqlx::query("DELETE FROM git_repo_env_branches WHERE env_id = ?")
            .bind(&env.id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(Some(env))
    }

    async fn list_repo_env_branches(
        &self,
        env_id: Option<&str>,
    ) -> Result<Vec<RepoEnvBranch>, PortError> {
        let rows = match env_id {
            Some(id) => {
                sqlx::query("SELECT * FROM git_repo_env_branches WHERE env_id = ? ORDER BY repo_id ASC")
                    .bind(id)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(storage_err)?
            }
            None => sqlx::query("SELECT * FROM git_repo_env_branches ORDER BY env_id ASC, repo_id ASC")
                .fetch_all(&self.pool)
                .await
                .map_err(storage_err)?,
        };
        rows.iter().map(row_to_repo_env_branch).collect()
    }

    async fn set_repo_env_branch(
        &self,
        repo_id: &str,
        env_id: &str,
        branch: Option<&str>,
        updated_at: i64,
    ) -> Result<(), PortError> {
        match branch.map(str::trim).filter(|b| !b.is_empty()) {
            Some(branch) => {
                sqlx::query(
                    "INSERT INTO git_repo_env_branches (repo_id, env_id, branch, updated_at)
                     VALUES (?, ?, ?, ?)
                     ON CONFLICT(repo_id, env_id) DO UPDATE SET
                       branch = excluded.branch,
                       updated_at = excluded.updated_at",
                )
                .bind(repo_id)
                .bind(env_id)
                .bind(branch)
                .bind(updated_at)
                .execute(&self.pool)
                .await
                .map_err(storage_err)?;
            }
            None => {
                sqlx::query(
                    "DELETE FROM git_repo_env_branches WHERE repo_id = ? AND env_id = ?",
                )
                .bind(repo_id)
                .bind(env_id)
                .execute(&self.pool)
                .await
                .map_err(storage_err)?;
            }
        }
        Ok(())
    }
}

fn row_to_git_env(row: &sqlx::sqlite::SqliteRow) -> Result<GitEnvProfile, PortError> {
    Ok(GitEnvProfile {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        domain: row
            .try_get::<Option<String>, _>("domain")
            .map_err(storage_err)?
            .unwrap_or_default(),
        jenkins_env: row
            .try_get::<Option<String>, _>("jenkins_env")
            .map_err(storage_err)?
            .unwrap_or_default(),
        created_at: row.try_get("created_at").map_err(storage_err)?,
    })
}

fn row_to_repo_env_branch(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<RepoEnvBranch, PortError> {
    Ok(RepoEnvBranch {
        repo_id: row.try_get("repo_id").map_err(storage_err)?,
        env_id: row.try_get("env_id").map_err(storage_err)?,
        branch: row.try_get("branch").map_err(storage_err)?,
        updated_at: row.try_get("updated_at").map_err(storage_err)?,
    })
}

fn row_to_gitlab_account(row: &sqlx::sqlite::SqliteRow) -> Result<GitLabAccount, PortError> {
    Ok(GitLabAccount {
        id: row.try_get("id").map_err(storage_err)?,
        name: row.try_get("name").map_err(storage_err)?,
        url: row.try_get("url").map_err(storage_err)?,
        local_dir: row.try_get("local_dir").map_err(storage_err)?,
        verify_tls: row
            .try_get::<i64, _>("verify_tls")
            .map_err(storage_err)?
            != 0,
        created_at: row.try_get("created_at").map_err(storage_err)?,
    })
}

#[async_trait]
impl GitLabStore for SqliteStore {
    async fn save_gitlab_account(&self, account: &GitLabAccount) -> Result<(), PortError> {
        sqlx::query(
            "INSERT INTO gitlab_accounts (id, name, url, local_dir, verify_tls, created_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name, url = excluded.url, local_dir = excluded.local_dir,
               verify_tls = excluded.verify_tls",
        )
        .bind(&account.id)
        .bind(&account.name)
        .bind(&account.url)
        .bind(&account.local_dir)
        .bind(if account.verify_tls { 1i64 } else { 0i64 })
        .bind(account.created_at)
        .execute(&self.pool)
        .await
        .map_err(storage_err)?;
        Ok(())
    }

    async fn list_gitlab_accounts(&self) -> Result<Vec<GitLabAccount>, PortError> {
        let rows = sqlx::query("SELECT * FROM gitlab_accounts ORDER BY created_at ASC")
            .fetch_all(&self.pool)
            .await
            .map_err(storage_err)?;
        rows.iter().map(row_to_gitlab_account).collect()
    }

    async fn get_gitlab_account(
        &self,
        reference: &str,
    ) -> Result<Option<GitLabAccount>, PortError> {
        let row = sqlx::query(
            "SELECT * FROM gitlab_accounts WHERE id = ? OR lower(name) = lower(?) LIMIT 1",
        )
        .bind(reference)
        .bind(reference)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage_err)?;
        row.as_ref().map(row_to_gitlab_account).transpose()
    }

    async fn remove_gitlab_account(
        &self,
        reference: &str,
    ) -> Result<Option<GitLabAccount>, PortError> {
        let Some(account) = self.get_gitlab_account(reference).await? else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM gitlab_accounts WHERE id = ?")
            .bind(&account.id)
            .execute(&self.pool)
            .await
            .map_err(storage_err)?;
        Ok(Some(account))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "mediterranean-store-{tag}-{}-{nanos}.db",
            std::process::id()
        ))
    }

    fn cleanup(path: &Path) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    fn message(id: &str, created_at: i64, read: bool, interactive: bool) -> MessageRecord {
        MessageRecord {
            id: id.to_string(),
            key: Some(format!("key-{id}")),
            level: MessageLevel::Info,
            title: format!("title-{id}"),
            summary: format!("summary-{id}"),
            content: format!("content-{id}"),
            page: "工作台".to_string(),
            page_id: Some("workspace".to_string()),
            created_at,
            read,
            muteable: true,
            interactive,
            actions: if interactive {
                vec![MessageActionMeta {
                    id: Some("retry".to_string()),
                    label: "重试".to_string(),
                    tone: Some("primary".to_string()),
                    dismiss: false,
                }]
            } else {
                Vec::new()
            },
        }
    }

    #[tokio::test]
    async fn message_roundtrip_pagination_and_filters() {
        let path = temp_db_path("messages");
        let store = SqliteStore::connect(&path).await.expect("connect");
        for i in 0..25 {
            let mut msg = message(&format!("m{i:02}"), 1_000 + i, i % 2 == 0, i % 5 == 0);
            msg.read = i >= 20;
            store.upsert_message(&msg).await.expect("upsert");
        }

        // Newest first; 25 items -> 10/page gives 3 pages.
        let page1 = store.list_messages(MessageFilter::All, 0, 10).await.unwrap();
        assert_eq!(page1.len(), 10);
        assert_eq!(page1[0].id, "m24");
        assert_eq!(page1[9].id, "m15");
        let page3 = store.list_messages(MessageFilter::All, 20, 10).await.unwrap();
        assert_eq!(page3.len(), 5);
        assert_eq!(page3[4].id, "m00");

        let counts = store.message_counts().await.unwrap();
        assert_eq!(counts.total, 25);
        assert_eq!(counts.unread, 20);
        assert_eq!(counts.interactive, 5);

        // Interactive filter + metadata survives round-trip.
        let interactive = store
            .list_messages(MessageFilter::Interactive, 0, 10)
            .await
            .unwrap();
        assert_eq!(interactive.len(), 5);
        assert_eq!(interactive[0].id, "m20");
        assert_eq!(interactive[0].actions[0].label, "重试");
        assert_eq!(store.count_messages(MessageFilter::Interactive).await.unwrap(), 5);

        // Upsert updates in place (no duplicate).
        let mut updated = message("m00", 9_999, false, false);
        updated.title = "updated-title".to_string();
        store.upsert_message(&updated).await.unwrap();
        assert_eq!(store.count_messages(MessageFilter::All).await.unwrap(), 25);
        let mut newest = store.list_messages(MessageFilter::All, 0, 1).await.unwrap();
        assert_eq!(newest.remove(0).title, "updated-title");

        // Mark read / all read / clear read / delete.
        assert!(store.set_message_read("m19", true).await.unwrap());
        assert_eq!(store.message_counts().await.unwrap().unread, 19);
        assert_eq!(store.mark_messages_by_key_read("key-m18").await.unwrap(), 1);
        let marked_read = store.mark_all_messages_read().await.unwrap();
        assert_eq!(marked_read, 18);
        assert_eq!(store.message_counts().await.unwrap().unread, 0);
        assert_eq!(store.count_messages(MessageFilter::Unread).await.unwrap(), 0);
        let cleared = store.clear_read_messages().await.unwrap();
        assert_eq!(cleared, 25);
        assert_eq!(store.count_messages(MessageFilter::All).await.unwrap(), 0);

        store.upsert_message(&message("solo", 1, false, false)).await.unwrap();
        assert!(store.delete_message("solo").await.unwrap());
        assert!(!store.delete_message("solo").await.unwrap());
        assert!(store.get_message("solo").await.unwrap().is_none());

        store.close().await;
        cleanup(&path);
    }

    #[tokio::test]
    async fn approval_lifecycle_and_activity_log() {
        let path = temp_db_path("approvals");
        let store = SqliteStore::connect(&path).await.expect("connect");
        let now = Utc::now().timestamp_millis();
        let req = |id: &str, cmd: &str, status: &str, expires_at: i64| ApprovalRequest {
            id: id.to_string(),
            kind: "exec".to_string(),
            target: "web-1".to_string(),
            command: cmd.to_string(),
            rule_id: "confirm-rm".to_string(),
            reason: "删除文件或目录".to_string(),
            status: status.to_string(),
            created_at: now,
            expires_at,
            decided_at: None,
            decided_via: None,
            consumed_at: None,
        };
        store
            .insert_approval(&req("a1", "rm -f /tmp/a.log", "pending", now + 60_000))
            .await
            .unwrap();
        store
            .insert_approval(&req("old", "rm -f /tmp/b.log", "pending", now - 1))
            .await
            .unwrap();

        // Pending list excludes expired requests.
        let pending = store.list_approvals(true, 50).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "a1");
        assert_eq!(store.list_approvals(false, 50).await.unwrap().len(), 2);

        // Cannot consume before approval.
        assert!(
            !store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp/a.log", "confirm-rm", now)
                .await
                .unwrap()
        );
        // Expired request cannot be approved.
        assert!(
            store
                .decide_approval("old", true, "desktop", now)
                .await
                .unwrap()
                .unwrap()
                .status
                == "pending"
        );

        let approved = store
            .decide_approval("a1", true, "desktop", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(approved.decided_via.as_deref(), Some("desktop"));
        // Second decision is a no-op (no longer pending).
        assert_eq!(
            store
                .decide_approval("a1", false, "desktop", now)
                .await
                .unwrap()
                .unwrap()
                .status,
            "approved"
        );

        // Binding must match host, command and rule exactly; expiry applies.
        assert!(
            !store
                .consume_approval("a1", "exec", "web-2", "rm -f /tmp/a.log", "confirm-rm", now)
                .await
                .unwrap()
        );
        assert!(
            !store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp", "confirm-rm", now)
                .await
                .unwrap()
        );
        assert!(
            !store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp/a.log", "confirm-sudo", now)
                .await
                .unwrap()
        );
        assert!(
            !store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp/a.log", "confirm-rm", now + 60_000)
                .await
                .unwrap()
        );
        assert!(
            store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp/a.log", "confirm-rm", now)
                .await
                .unwrap()
        );
        // Single use.
        assert!(
            !store
                .consume_approval("a1", "exec", "web-1", "rm -f /tmp/a.log", "confirm-rm", now)
                .await
                .unwrap()
        );
        let consumed = store.get_approval("a1").await.unwrap().unwrap();
        assert_eq!(consumed.status, "consumed");
        assert_eq!(consumed.consumed_at, Some(now));

        // Activity log is newest-first and bounded.
        for i in 0..5 {
            let id = store
                .append_activity(&NewActivity {
                    ts: 1_000 + i,
                    actor: "cli".to_string(),
                    kind: "exec".to_string(),
                    target: "web-1".to_string(),
                    command: Some(format!("echo {i}")),
                    ok: i % 2 == 0,
                    exit_code: Some(i as i32),
                    summary: format!("s{i}"),
                })
                .await
                .unwrap();
            assert!(id > 0);
        }
        let activity = store.list_activity(3).await.unwrap();
        assert_eq!(activity.len(), 3);
        assert_eq!(activity[0].summary, "s4");
        assert!(activity[0].ok);
        assert!(!activity[1].ok);
        assert_eq!(activity[0].actor, "cli");

        store.close().await;
        cleanup(&path);
    }
}

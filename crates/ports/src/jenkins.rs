use std::collections::BTreeMap;

use async_trait::async_trait;
use domain::{JenkinsJob, JenkinsServer};
use serde::{Deserialize, Serialize};

use crate::PortError;

#[derive(Debug, Clone)]
pub struct JenkinsConn {
    pub url: String,
    pub username: String,
    pub token: String,
    pub verify_tls: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JenkinsJobInfo {
    pub name: String,
    pub full_name: String,
    pub group: String,
    pub url: String,
    pub color: Option<String>,
    pub last_build_number: Option<u32>,
    pub last_build_result: Option<String>,
    pub last_success_number: Option<u32>,
    pub last_success_time: Option<i64>,
    pub last_success_duration_ms: Option<i64>,
    pub last_failure_number: Option<u32>,
    pub last_failure_time: Option<i64>,
    pub last_duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JenkinsChange {
    pub commit_id: Option<String>,
    pub author: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JenkinsJobConfigInfo {
    /// Git SCM repository URL parsed from the job's config.xml.
    pub scm_url: Option<String>,
    /// IPv4 addresses referenced by the job's config (e.g. hard-coded deploy
    /// target hosts in build shell commands). Used as a fallback when a build
    /// has no `server_ip` parameter.
    pub deploy_ips: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JenkinsBuildInfo {
    pub number: u32,
    pub result: Option<String>,
    pub building: bool,
    pub timestamp: Option<i64>,
    pub duration_ms: Option<i64>,
    pub url: Option<String>,
    pub parameters: BTreeMap<String, String>,
    pub commit_sha: Option<String>,
    pub branch: Option<String>,
    pub triggered_by: Option<String>,
    pub changes: Vec<JenkinsChange>,
}

#[async_trait]
pub trait JenkinsApi: Send + Sync {
    /// Connectivity probe; returns a short description of the Jenkins mode.
    async fn test_connection(&self, conn: &JenkinsConn) -> Result<String, PortError>;
    async fn list_jobs(&self, conn: &JenkinsConn) -> Result<Vec<JenkinsJobInfo>, PortError>;
    async fn list_builds(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
        limit: u32,
    ) -> Result<Vec<JenkinsBuildInfo>, PortError>;
    async fn get_build(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
        number: u32,
    ) -> Result<JenkinsBuildInfo, PortError>;
    /// Extract Git SCM URL and deployment target IPs from the job's `config.xml`.
    async fn get_job_config_info(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
    ) -> Result<JenkinsJobConfigInfo, PortError>;
}

#[async_trait]
pub trait JenkinsStore: Send + Sync {
    async fn save_jenkins_server(&self, server: &JenkinsServer) -> Result<(), PortError>;
    async fn list_jenkins_servers(&self) -> Result<Vec<JenkinsServer>, PortError>;
    async fn get_jenkins_server(&self, reference: &str) -> Result<Option<JenkinsServer>, PortError>;
    async fn remove_jenkins_server(
        &self,
        reference: &str,
    ) -> Result<Option<JenkinsServer>, PortError>;
    async fn replace_jenkins_jobs(
        &self,
        server_id: &str,
        jobs: &[JenkinsJob],
    ) -> Result<(), PortError>;
    async fn list_jenkins_jobs(
        &self,
        server_id: Option<&str>,
    ) -> Result<Vec<JenkinsJob>, PortError>;
}

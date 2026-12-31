//! Jenkins integration models: configured server, synced jobs and builds.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JenkinsServer {
    pub id: String,
    pub name: String,
    /// Base URL without trailing slash, e.g. `https://jenkins.example.com`.
    pub url: String,
    pub username: String,
    pub verify_tls: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JenkinsJob {
    pub id: String,
    pub server_id: String,
    /// Short job name, e.g. `gateway-dev`.
    pub name: String,
    /// Full job path for folder jobs (`folder/job`), otherwise equals `name`.
    pub full_name: String,
    /// Jenkins Dashboard view/group name the job belongs to (empty when none).
    pub group: String,
    pub url: String,
    pub color: Option<String>,
    /// Service prefix parsed from the job name (`gateway`).
    pub service: String,
    /// Environment suffix parsed from the job name (`dev`, `test`, `hw-prod`).
    /// Empty when no known suffix matches.
    pub environment: String,
    pub last_build_number: Option<u32>,
    pub last_build_result: Option<String>,
    pub last_success_number: Option<u32>,
    pub last_success_time: Option<i64>,
    pub last_success_duration_ms: Option<i64>,
    pub last_failure_number: Option<u32>,
    pub last_failure_time: Option<i64>,
    pub last_duration_ms: Option<i64>,
    pub synced_at: i64,
}

/// Known environment suffixes, longest first so `hw-prod` wins over `prod`.
pub const JENKINS_ENV_SUFFIXES: &[&str] = &["hw-prod", "hw-test", "prod", "uat", "test", "dev"];

/// Split a job name into `(service, environment)`.
///
/// `gateway-hw-prod` -> `("gateway", "hw-prod")`; unknown suffixes keep the
/// whole name as service and return an empty environment.
pub fn split_job_name(name: &str) -> (String, String) {
    match (name.rsplit_once('-'), name) {
        (Some(_), _) => {
            let lower = name.to_ascii_lowercase();
            for env in JENKINS_ENV_SUFFIXES {
                let suffix = format!("-{env}");
                if lower.ends_with(&suffix) && name.len() > suffix.len() {
                    let service = name[..name.len() - suffix.len()].to_string();
                    return (service, (*env).to_string());
                }
            }
            (name.to_string(), String::new())
        }
        (None, _) => (name.to_string(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_job_names() {
        assert_eq!(
            split_job_name("gateway-dev"),
            ("gateway".into(), "dev".into())
        );
        assert_eq!(
            split_job_name("gateway-hw-prod"),
            ("gateway".into(), "hw-prod".into())
        );
        assert_eq!(
            split_job_name("pms-device-test"),
            ("pms-device".into(), "test".into())
        );
        assert_eq!(split_job_name("nightly"), ("nightly".into(), "".into()));
    }
}

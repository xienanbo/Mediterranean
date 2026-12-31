//! Jenkins REST API adapter.
//!
//! Uses the classic Jenkins JSON API with basic auth (`username` + API token).
//! Jobs can live at the root or inside folders (one level of nesting is
//! flattened; deeper nesting is handled recursively as Jenkins returns it).

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;
use ports::{
    JenkinsApi, JenkinsBuildInfo, JenkinsChange, JenkinsConn, JenkinsJobConfigInfo,
    JenkinsJobInfo, PortError,
};
use reqwest::Client;
use serde_json::Value;

const JOB_TREE: &str = "name,fullName,url,color,lastBuild[number,result,timestamp,duration],lastSuccessfulBuild[number,result,timestamp,duration],lastFailedBuild[number,result,timestamp,duration]";
const VIEW_TREE: &str = "views[name,url,jobs[name,fullName,url]]";
const BUILD_FIELDS: &str = "number,result,timestamp,duration,url,building,actions[parameters[name,value],lastBuiltRevision[SHA1,branch[name]],causes[shortDescription,userName]],changeSet[items[commitId,author[fullName],msg,comment]]";

pub struct HttpJenkins {
    timeout: Duration,
}

impl Default for HttpJenkins {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpJenkins {
    pub fn new() -> Self {
        Self {
            timeout: Duration::from_secs(20),
        }
    }

    fn client(&self, conn: &JenkinsConn) -> Result<Client, PortError> {
        Client::builder()
            .timeout(self.timeout)
            .danger_accept_invalid_certs(!conn.verify_tls)
            .build()
            .map_err(|e| PortError::Jenkins(format!("build http client: {e}")))
    }

    async fn get_json(
        &self,
        client: &Client,
        conn: &JenkinsConn,
        url: &str,
        tree: Option<&str>,
    ) -> Result<(Value, Option<String>), PortError> {
        let mut request = client
            .get(url)
            .basic_auth(&conn.username, Some(&conn.token))
            .header("Accept", "application/json");
        if let Some(tree) = tree {
            request = request.query(&[("tree", tree)]);
        }
        let response = request
            .send()
            .await
            .map_err(|e| PortError::Jenkins(format!("request {url} failed: {e}")))?;
        let status = response.status();
        let version = response
            .headers()
            .get("x-jenkins")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let body = response
            .text()
            .await
            .map_err(|e| PortError::Jenkins(format!("read {url} response: {e}")))?;
        if !status.is_success() {
            let snippet: String = body.chars().take(200).collect();
            return Err(PortError::Jenkins(format!(
                "Jenkins returned HTTP {} for {url}: {}",
                status.as_u16(),
                snippet.trim()
            )));
        }
        let value: Value = serde_json::from_str(&body)
            .map_err(|e| PortError::Jenkins(format!("invalid Jenkins JSON from {url}: {e}")))?;
        Ok((value, version))
    }

    fn api_url(base: &str, path: &str) -> String {
        format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    fn job_base(conn: &JenkinsConn, job_url: &str) -> String {
        let trimmed = job_url.trim();
        let absolute = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            Self::api_url(&conn.url, trimmed)
        };
        if absolute.ends_with('/') {
            absolute
        } else {
            format!("{absolute}/")
        }
    }

    fn flatten_jobs(value: &Value, out: &mut Vec<JenkinsJobInfo>) {
        let Some(jobs) = value.get("jobs").and_then(|j| j.as_array()) else {
            return;
        };
        for job in jobs {
            if let Some(children) = job.get("jobs").and_then(|j| j.as_array()) {
                if !children.is_empty() {
                    for child in children {
                        if let Some(nested) = child.get("jobs").and_then(|j| j.as_array()) {
                            if !nested.is_empty() {
                                Self::flatten_jobs(child, out);
                                continue;
                            }
                        }
                        out.push(Self::parse_job(child));
                    }
                    continue;
                }
            }
            out.push(Self::parse_job(job));
        }
    }

    fn is_default_view(name: &str, url: &str) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "all" | "全部" | "all jobs" | "所有" | "my views" | "我的视图" | "全部项目"
        ) || url.to_ascii_lowercase().contains("/view/all/")
    }

    /// Jenkins Dashboard views act as project groups in the tree. Map each job
    /// to the first non-default view that contains it; leave unmatched jobs
    /// empty so callers can apply a fallback group.
    fn apply_view_groups(value: &Value, jobs: &mut [JenkinsJobInfo]) {
        let Some(views) = value.get("views").and_then(|v| v.as_array()) else {
            return;
        };
        for view in views {
            let name = view
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or_default();
            let url = view.get("url").and_then(|v| v.as_str()).unwrap_or_default();
            if name.is_empty() || Self::is_default_view(name, url) {
                continue;
            }
            let Some(view_jobs) = view.get("jobs").and_then(|v| v.as_array()) else {
                continue;
            };
            for view_job in view_jobs {
                let full_name = view_job
                    .get("fullName")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty());
                let short_name = view_job
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                for job in jobs.iter_mut() {
                    if !job.group.is_empty() {
                        continue;
                    }
                    let matched = match full_name {
                        Some(full) => full == job.full_name,
                        None => !short_name.is_empty() && short_name == job.name,
                    };
                    if matched {
                        job.group = name.to_string();
                    }
                }
            }
        }
    }

    fn parse_job(job: &Value) -> JenkinsJobInfo {
        let name = job
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let full_name = job
            .get("fullName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&name)
            .to_string();
        let url = job
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let color = job
            .get("color")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let last = job.get("lastBuild");
        let success = job.get("lastSuccessfulBuild");
        let failure = job.get("lastFailedBuild");
        JenkinsJobInfo {
            name,
            full_name,
            group: String::new(),
            url,
            color,
            last_build_number: build_number(last).or_else(|| build_number(success)),
            last_build_result: first_str(last, "result"),
            last_success_number: build_number(success),
            last_success_time: build_num_i64(success, "timestamp"),
            last_success_duration_ms: build_num_i64(success, "duration"),
            last_failure_number: build_number(failure),
            last_failure_time: build_num_i64(failure, "timestamp"),
            last_duration_ms: build_num_i64(last, "duration"),
        }
    }

    fn parse_build(value: &Value) -> JenkinsBuildInfo {
        let mut info = JenkinsBuildInfo {
            number: value.get("number").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            result: value
                .get("result")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            building: value
                .get("building")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            timestamp: value.get("timestamp").and_then(|v| v.as_i64()),
            duration_ms: value.get("duration").and_then(|v| v.as_i64()),
            url: value
                .get("url")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            ..Default::default()
        };
        let mut parameters = BTreeMap::new();
        if let Some(actions) = value.get("actions").and_then(|v| v.as_array()) {
            for action in actions {
                if let Some(params) = action.get("parameters").and_then(|v| v.as_array()) {
                    for param in params {
                        let name = param.get("name").and_then(|v| v.as_str());
                        let raw = param.get("value");
                        if let (Some(name), Some(raw)) = (name, raw) {
                            if let Some(text) = scalar_to_string(raw) {
                                parameters.insert(name.to_string(), text);
                            }
                        }
                    }
                }
                if info.commit_sha.is_none() {
                    if let Some(revision) = action.get("lastBuiltRevision") {
                        info.commit_sha = revision
                            .get("SHA1")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string());
                        info.branch = revision
                            .get("branch")
                            .and_then(|v| v.as_array())
                            .and_then(|branches| branches.first())
                            .and_then(|b| b.get("name"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                    }
                }
                if info.triggered_by.is_none() {
                    if let Some(causes) = action.get("causes").and_then(|v| v.as_array()) {
                        if let Some(cause) = causes.first() {
                            info.triggered_by = cause
                                .get("userName")
                                .and_then(|v| v.as_str())
                                .or_else(|| {
                                    cause.get("shortDescription").and_then(|v| v.as_str())
                                })
                                .map(|s| s.to_string());
                        }
                    }
                }
            }
        }
        if let Some(items) = value
            .get("changeSet")
            .and_then(|v| v.get("items"))
            .and_then(|v| v.as_array())
        {
            for item in items {
                let change = JenkinsChange {
                    commit_id: item
                        .get("commitId")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    author: item
                        .get("author")
                        .and_then(|v| v.get("fullName"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    message: item
                        .get("msg")
                        .or_else(|| item.get("comment"))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                };
                info.changes.push(change);
            }
        }
        // Fallbacks when the built-in revision action is not present: commit
        // parameters (e.g. GIT_COMMIT / commit_sha) or the newest change.
        if info.commit_sha.is_none() {
            info.commit_sha = params_commit(&parameters)
                .or_else(|| {
                    info.changes
                        .iter()
                        .find_map(|change| change.commit_id.clone())
                });
        }
        if info.branch.is_none() {
            info.branch = params_clone(&parameters, &["branch", "git_branch", "BRANCH_NAME", "GIT_BRANCH"]);
        }
        if info.triggered_by.is_none() {
            info.triggered_by = params_clone(&parameters, &["user", "operator", "triggered_by"]);
        }
        info.parameters = parameters;
        info
    }
}

fn build_number(value: Option<&Value>) -> Option<u32> {
    value
        .and_then(|v| v.get("number"))
        .and_then(|v| v.as_u64())
        .map(|n| n as u32)
}

fn build_num_i64(value: Option<&Value>, field: &str) -> Option<i64> {
    value.and_then(|v| v.get(field)).and_then(|v| v.as_i64())
}

fn first_str(value: Option<&Value>, field: &str) -> Option<String> {
    value
        .and_then(|v| v.get(field))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn is_commit_hash(value: &str) -> bool {
    let text = value.trim();
    (7..=40).contains(&text.len()) && text.chars().all(|c| c.is_ascii_hexdigit())
}

fn params_commit(parameters: &BTreeMap<String, String>) -> Option<String> {
    // Prefer an explicit 40-char hash, then any hex-looking value.
    let mut fallback: Option<String> = None;
    for (name, value) in parameters {
        let lower = name.to_ascii_lowercase();
        let looks_rev = lower.contains("commit")
            || lower.contains("sha")
            || lower.contains("revision")
            || lower.contains("git_commit");
        if !looks_rev || !is_commit_hash(value) {
            continue;
        }
        if value.trim().len() == 40 {
            return Some(value.trim().to_string());
        }
        fallback.get_or_insert_with(|| value.trim().to_string());
    }
    fallback
}

fn params_clone(parameters: &BTreeMap<String, String>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = parameters.get(*key) {
            if !value.trim().is_empty() {
                return Some(value.trim().to_string());
            }
        }
    }
    None
}

fn extract_git_url(xml: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    let mut rest = xml;
    while let Some(start) = rest.find("<url>") {
        let after = &rest[start + 5..];
        let Some(end) = after.find("</url>") else {
            break;
        };
        let value = after[..end].trim();
        if !value.is_empty() {
            let lower = value.to_ascii_lowercase();
            if lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.starts_with("git@")
                || lower.starts_with("ssh://")
            {
                if lower.ends_with(".git") {
                    return Some(value.to_string());
                }
                fallback.get_or_insert_with(|| value.to_string());
            }
        }
        rest = &after[end + 6..];
    }
    fallback
}

fn is_valid_ipv4(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 3
                && p.chars().all(|c| c.is_ascii_digit())
                && p.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
        })
}

fn extract_ipv4s(xml: &str) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    for token in xml.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let token = token.trim_matches('.');
        if is_valid_ipv4(token) {
            set.insert(token.to_string());
        }
    }
    set.into_iter().collect()
}

#[async_trait]
impl JenkinsApi for HttpJenkins {
    async fn test_connection(&self, conn: &JenkinsConn) -> Result<String, PortError> {
        let client = self.client(conn)?;
        let url = Self::api_url(&conn.url, "api/json");
        let (value, version) = self
            .get_json(&client, conn, &url, Some("mode,nodeName"))
            .await?;
        let mode = value
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        Ok(match version {
            Some(v) => format!("Jenkins {v} (mode={mode})"),
            None => format!("Jenkins (mode={mode})"),
        })
    }

    async fn list_jobs(&self, conn: &JenkinsConn) -> Result<Vec<JenkinsJobInfo>, PortError> {
        let client = self.client(conn)?;
        let url = Self::api_url(&conn.url, "api/json");
        let nested = format!(
            "jobs[{JOB_TREE},jobs[{JOB_TREE},jobs[{JOB_TREE}]]]"
        );
        let (value, _) = self
            .get_json(&client, conn, &url, Some(&nested))
            .await?;
        let mut jobs = Vec::new();
        HttpJenkins::flatten_jobs(&value, &mut jobs);
        if let Ok((views_value, _)) = self
            .get_json(&client, conn, &url, Some(VIEW_TREE))
            .await
        {
            HttpJenkins::apply_view_groups(&views_value, &mut jobs);
        }
        for job in &mut jobs {
            if job.group.is_empty() {
                if let Some((folder, _)) = job.full_name.rsplit_once('/') {
                    job.group = folder.to_string();
                }
            }
        }
        Ok(jobs)
    }

    async fn list_builds(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
        limit: u32,
    ) -> Result<Vec<JenkinsBuildInfo>, PortError> {
        let client = self.client(conn)?;
        let base = Self::job_base(conn, job_url);
        let url = format!("{}api/json", base);
        let tree = format!("builds[{BUILD_FIELDS}]{{0,{}}}", limit.clamp(1, 100));
        let (value, _) = self.get_json(&client, conn, &url, Some(&tree)).await?;
        let builds = value
            .get("builds")
            .and_then(|v| v.as_array())
            .map(|items| items.iter().map(HttpJenkins::parse_build).collect())
            .unwrap_or_default();
        Ok(builds)
    }

    async fn get_build(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
        number: u32,
    ) -> Result<JenkinsBuildInfo, PortError> {
        let client = self.client(conn)?;
        let base = Self::job_base(conn, job_url);
        let url = format!("{base}{number}/api/json");
        let (value, _) = self.get_json(&client, conn, &url, Some(BUILD_FIELDS)).await?;
        Ok(HttpJenkins::parse_build(&value))
    }

    async fn get_job_config_info(
        &self,
        conn: &JenkinsConn,
        job_url: &str,
    ) -> Result<JenkinsJobConfigInfo, PortError> {
        let client = self.client(conn)?;
        let base = Self::job_base(conn, job_url);
        let url = format!("{base}config.xml");
        let response = client
            .get(&url)
            .basic_auth(&conn.username, Some(&conn.token))
            .send()
            .await
            .map_err(|e| PortError::Jenkins(format!("request {url} failed: {e}")))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| PortError::Jenkins(format!("read {url} response: {e}")))?;
        if !status.is_success() {
            let snippet: String = body.chars().take(200).collect();
            return Err(PortError::Jenkins(format!(
                "Jenkins returned HTTP {} for {url}: {}",
                status.as_u16(),
                snippet.trim()
            )));
        }
        Ok(JenkinsJobConfigInfo {
            scm_url: extract_git_url(&body),
            deploy_ips: extract_ipv4s(&body),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_build_revision_from_actions() {
        let value = json!({
            "number": 78,
            "result": "SUCCESS",
            "building": false,
            "timestamp": 1700000000000u64,
            "duration": 72000,
            "url": "https://jenkins/job/gateway-dev/78/",
            "actions": [
                {"parameters": [{"name": "BRANCH", "value": "main"}, {"name": "RETRY", "value": 3}]},
                {"lastBuiltRevision": {"SHA1": "0123456789abcdef0123456789abcdef01234567", "branch": [{"name": "origin/main"}]}},
                {"causes": [{"userName": "alice", "shortDescription": "Started by user alice"}]}
            ],
            "changeSet": {"items": [{"commitId": "fedcba", "author": {"fullName": "Bob"}, "msg": "fix"}]}
        });
        let build = HttpJenkins::parse_build(&value);
        assert_eq!(build.number, 78);
        assert_eq!(build.result.as_deref(), Some("SUCCESS"));
        assert_eq!(build.parameters.get("BRANCH").map(String::as_str), Some("main"));
        assert_eq!(build.parameters.get("RETRY").map(String::as_str), Some("3"));
        assert_eq!(
            build.commit_sha.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(build.branch.as_deref(), Some("origin/main"));
        assert_eq!(build.triggered_by.as_deref(), Some("alice"));
        assert_eq!(build.changes.len(), 1);
        assert_eq!(build.changes[0].commit_id.as_deref(), Some("fedcba"));
    }

    #[test]
    fn falls_back_to_commit_parameter_and_change_set() {
        let value = json!({
            "number": 5,
            "result": "SUCCESS",
            "actions": [{"parameters": [{"name": "GIT_COMMIT", "value": "abcdef1234567890"}]}]
        });
        assert_eq!(
            HttpJenkins::parse_build(&value).commit_sha.as_deref(),
            Some("abcdef1234567890")
        );
        let value = json!({
            "number": 6,
            "result": "SUCCESS",
            "actions": [],
            "changeSet": {"items": [{"commitId": "1234567890abcdef1234567890abcdef12345678", "msg": "m"}]}
        });
        assert_eq!(
            HttpJenkins::parse_build(&value).commit_sha.as_deref(),
            Some("1234567890abcdef1234567890abcdef12345678")
        );
    }

    #[test]
    fn flattens_folder_jobs() {
        let value = json!({
            "jobs": [
                {"name": "gateway-dev", "fullName": "gateway-dev", "url": "u", "lastSuccessfulBuild": {"number": 7, "timestamp": 10, "duration": 20}},
                {"name": "team", "fullName": "team", "url": "f", "jobs": [
                    {"name": "svc-test", "fullName": "team/svc-test", "url": "v", "lastSuccessfulBuild": {"number": 3}}
                ]}
            ]
        });
        let mut out = Vec::new();
        HttpJenkins::flatten_jobs(&value, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "gateway-dev");
        assert_eq!(out[0].last_success_number, Some(7));
        assert_eq!(out[1].full_name, "team/svc-test");
    }
}

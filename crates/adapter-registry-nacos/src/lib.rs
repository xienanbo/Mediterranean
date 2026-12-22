//! Nacos registry adapter using the v1 OpenAPI:
//! - POST /nacos/v1/auth/login (optional username/password)
//! - GET  /nacos/v1/console/namespaces (discover all namespaces)
//! - GET  /nacos/v1/ns/catalog/services (paged service list per namespace)
//! - GET  /nacos/v1/ns/instance/list   (instances of one service)
//!
//! A registry source represents a single connection (URL + optional auth).
//! Namespaces and groups are discovered on every sync, not configured.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::Utc;
use cloud_common::http_client;
use domain::{RegistryConfig, RegistrySource, ServiceInstance};
use ports::{PortError, RegistryProvider};
use serde_json::Value;

const PAGE_SIZE: u64 = 200;
const MAX_PAGES: u64 = 50;

pub struct NacosRegistry {
    client: reqwest::Client,
}

impl NacosRegistry {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }

    async fn login(&self, base: &str, username: &str, password: &str) -> Result<String, PortError> {
        let url = format!("{base}/nacos/v1/auth/login");
        let response = self
            .client
            .post(&url)
            .form(&[("username", username), ("password", password)])
            .send()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos login request failed: {e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos login read body failed: {e}")))?;
        if !status.is_success() {
            return Err(PortError::Cloud(format!(
                "nacos login failed (HTTP {status}): {}",
                truncate(&text, 200)
            )));
        }
        let json: Value = serde_json::from_str(&text).map_err(|e| {
            PortError::Cloud(format!(
                "nacos login invalid JSON: {e}; body={}",
                truncate(&text, 200)
            ))
        })?;
        json["accessToken"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| PortError::Cloud("nacos login response missing accessToken".into()))
    }

    async fn get_json(
        &self,
        url: &str,
        params: &[(&str, String)],
        token: Option<&str>,
    ) -> Result<Value, PortError> {
        let mut request = self.client.get(url).query(params);
        if let Some(token) = token {
            request = request.query(&[("accessToken", token)]);
        }
        let response = request
            .send()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos request failed: {e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos read body failed: {e}")))?;
        if !status.is_success() {
            return Err(PortError::Cloud(format!(
                "nacos HTTP {status}: {}",
                truncate(&text, 300)
            )));
        }
        serde_json::from_str(&text).map_err(|e| {
            PortError::Cloud(format!(
                "nacos invalid JSON: {e}; body={}",
                truncate(&text, 300)
            ))
        })
    }

    async fn get_text(
        &self,
        url: &str,
        params: &[(&str, String)],
        token: Option<&str>,
    ) -> Result<String, PortError> {
        let mut request = self.client.get(url).query(params);
        if let Some(token) = token {
            request = request.query(&[("accessToken", token)]);
        }
        let response = request
            .send()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos request failed: {e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| PortError::Cloud(format!("nacos read body failed: {e}")))?;
        if !status.is_success() {
            return Err(PortError::Cloud(format!(
                "nacos HTTP {status}: {}",
                truncate(&text, 300)
            )));
        }
        Ok(text)
    }

    async fn auth_token(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<Option<String>, PortError> {
        let base = source.server_url.trim_end_matches('/');
        match &source.username {
            Some(username) if !username.trim().is_empty() => {
                let password = password.ok_or_else(|| {
                    PortError::Cloud("nacos password is missing from the vault".into())
                })?;
                Ok(Some(self.login(base, username, password).await?))
            }
            _ => Ok(None),
        }
    }

    async fn list_namespaces(
        &self,
        base: &str,
        token: Option<&str>,
    ) -> Result<Vec<String>, PortError> {
        let json = self
            .get_json(&format!("{base}/nacos/v1/console/namespaces"), &[], token)
            .await?;
        Ok(parse_namespaces(&json))
    }

    async fn list_services_in_namespace(
        &self,
        base: &str,
        token: Option<&str>,
        namespace_raw: &str,
    ) -> Result<Vec<(String, String)>, PortError> {
        let mut services: Vec<(String, String)> = Vec::new();
        let mut page_no = 1u64;
        loop {
            let mut params: Vec<(&str, String)> = vec![
                ("hasIpCount", "false".to_string()),
                ("withInstances", "false".to_string()),
                ("pageNo", page_no.to_string()),
                ("pageSize", PAGE_SIZE.to_string()),
            ];
            if !namespace_raw.is_empty() {
                params.push(("namespaceId", namespace_raw.to_string()));
            }
            // No groupName filter: a connection covers every group.
            let json = self
                .get_json(
                    &format!("{base}/nacos/v1/ns/catalog/services"),
                    &params,
                    token,
                )
                .await?;
            let batch = parse_services(&json, "DEFAULT_GROUP");
            let count = json["count"]
                .as_u64()
                .unwrap_or(services.len() as u64 + batch.len() as u64);
            if batch.is_empty() {
                break;
            }
            for item in batch {
                if !services.contains(&item) {
                    services.push(item);
                }
            }
            if services.len() as u64 >= count || page_no >= MAX_PAGES {
                break;
            }
            page_no += 1;
        }
        Ok(services)
    }
}

impl Default for NacosRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}

fn display_namespace(namespace: &str) -> String {
    let trimmed = namespace.trim();
    if trimmed.is_empty() {
        "public".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parse `/nacos/v1/console/namespaces`. Public namespace is normalized to the
/// empty id (Nacos' public namespace id); "public" is also accepted.
pub fn parse_namespaces(json: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(list) = json["data"].as_array() {
        for item in list {
            let raw = item["namespace"].as_str().unwrap_or("").trim();
            let ns = if raw.eq_ignore_ascii_case("public") {
                String::new()
            } else {
                raw.to_string()
            };
            if !out.contains(&ns) {
                out.push(ns);
            }
        }
    }
    if !out.iter().any(|n| n.is_empty()) {
        out.insert(0, String::new());
    }
    out
}

pub fn parse_services(json: &Value, default_group: &str) -> Vec<(String, String)> {
    let list = json["serviceList"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for item in &list {
        let name = item["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        let group = item["groupName"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(default_group)
            .to_string();
        if !out.iter().any(|(g, n)| g == &group && n == &name) {
            out.push((group, name));
        }
    }
    out
}

pub fn parse_instances(
    json: &Value,
    source: &RegistrySource,
    namespace: &str,
    service: &str,
    group: &str,
) -> Result<Vec<ServiceInstance>, PortError> {
    let hosts = json
        .get("hosts")
        .and_then(|v| v.as_array())
        .or_else(|| {
            json.pointer("/data/hosts")
                .and_then(|v| v.as_array())
        })
        .cloned()
        .ok_or_else(|| {
            PortError::Cloud(format!(
                "nacos instance response missing hosts: {}",
                truncate(&json.to_string(), 200)
            ))
        })?;
    let namespace = display_namespace(namespace);
    let now = Utc::now();
    let mut out = Vec::new();
    for host in &hosts {
        let ip = host["ip"].as_str().unwrap_or("").trim().to_string();
        let port = host["port"].as_u64().unwrap_or(0) as u16;
        if ip.is_empty() {
            continue;
        }
        let healthy = host["healthy"]
            .as_bool()
            .or_else(|| host["valid"].as_bool())
            .unwrap_or(true);
        let enabled = host["enabled"].as_bool().unwrap_or(true);
        let weight = host["weight"].as_f64();
        let cluster = host["clusterName"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("DEFAULT")
            .to_string();
        let mut metadata = BTreeMap::new();
        if let Some(map) = host["metadata"].as_object() {
            for (k, v) in map {
                let text = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                metadata.insert(k.clone(), text);
            }
        }
        out.push(ServiceInstance {
            registry_id: source.id.clone(),
            namespace: namespace.clone(),
            group: group.to_string(),
            service: service.to_string(),
            ip,
            port,
            healthy,
            enabled,
            weight,
            cluster,
            metadata,
            fetched_at: now,
        });
    }
    Ok(out)
}

#[async_trait]
impl RegistryProvider for NacosRegistry {
    fn provider(&self) -> &'static str {
        "nacos"
    }

    async fn list_instances(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<Vec<ServiceInstance>, PortError> {
        let base = source.server_url.trim_end_matches('/').to_string();
        let token = self.auth_token(source, password).await?;

        // 1. discover namespaces; fall back to public-only if the console
        //    endpoint is unavailable on this Nacos-compatible server.
        let namespaces = match self.list_namespaces(&base, token.as_deref()).await {
            Ok(list) if !list.is_empty() => list,
            _ => vec![String::new()],
        };

        // 2. list services in every namespace (all groups, paged)
        let mut out = Vec::new();
        for namespace in &namespaces {
            let services = self
                .list_services_in_namespace(&base, token.as_deref(), namespace)
                .await?;
            // 3. fetch instances for each service
            for (group, service) in &services {
                let mut params: Vec<(&str, String)> = vec![
                    ("serviceName", service.clone()),
                    ("groupName", group.clone()),
                    ("healthyOnly", "false".to_string()),
                ];
                if !namespace.is_empty() {
                    params.push(("namespaceId", namespace.clone()));
                }
                let json = self
                    .get_json(
                        &format!("{base}/nacos/v1/ns/instance/list"),
                        &params,
                        token.as_deref(),
                    )
                    .await?;
                let mut instances =
                    parse_instances(&json, source, namespace, service, group)?;
                out.append(&mut instances);
            }
        }
        Ok(out)
    }

    async fn list_configs(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<Vec<RegistryConfig>, PortError> {
        let base = source.server_url.trim_end_matches('/').to_string();
        let token = self.auth_token(source, password).await?;
        let namespaces = match self.list_namespaces(&base, token.as_deref()).await {
            Ok(list) if !list.is_empty() => list,
            _ => vec![String::new()],
        };
        let mut out: Vec<RegistryConfig> = Vec::new();
        for namespace in &namespaces {
            let now = Utc::now();
            let mut page_no = 1u64;
            let mut collected = 0u64;
            loop {
                let mut params: Vec<(&str, String)> = vec![
                    ("search", "blur".to_string()),
                    ("dataId", String::new()),
                    ("group", String::new()),
                    ("pageNo", page_no.to_string()),
                    ("pageSize", PAGE_SIZE.to_string()),
                ];
                if !namespace.is_empty() {
                    params.push(("tenant", namespace.clone()));
                }
                let json = match self
                    .get_json(&format!("{base}/nacos/v1/cs/configs"), &params, token.as_deref())
                    .await
                {
                    Ok(value) => value,
                    // Some Nacos-compatible servers do not expose config APIs.
                    Err(_) => break,
                };
                let total = json["totalCount"].as_u64().unwrap_or(0);
                let items = json["pageItems"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    break;
                }
                for item in &items {
                    let data_id = item["dataId"].as_str().unwrap_or("").trim().to_string();
                    if data_id.is_empty() {
                        continue;
                    }
                    let group = item["group"]
                        .as_str()
                        .filter(|g| !g.trim().is_empty())
                        .unwrap_or("DEFAULT_GROUP")
                        .trim()
                        .to_string();
                    let mut content = item["content"].as_str().unwrap_or("").to_string();
                    if content.is_empty() {
                        let mut detail_params: Vec<(&str, String)> = vec![
                            ("dataId", data_id.clone()),
                            ("group", group.clone()),
                        ];
                        if !namespace.is_empty() {
                            detail_params.push(("tenant", namespace.clone()));
                        }
                        if let Ok(text) = self
                            .get_text(
                                &format!("{base}/nacos/v1/cs/configs"),
                                &detail_params,
                                token.as_deref(),
                            )
                            .await
                        {
                            content = text;
                        }
                    }
                    let app_name = item["appName"]
                        .as_str()
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_string);
                    let description = item["desc"]
                        .as_str()
                        .or_else(|| item["description"].as_str())
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_string);
                    out.push(RegistryConfig {
                        registry_id: source.id.clone(),
                        namespace: display_namespace(namespace),
                        group,
                        data_id,
                        config_type: item["type"]
                            .as_str()
                            .filter(|v| !v.trim().is_empty())
                            .unwrap_or("text")
                            .to_string(),
                        app_name,
                        description,
                        content,
                        md5: item["md5"].as_str().map(str::to_string),
                        fetched_at: now,
                    });
                    collected += 1;
                }
                if items.len() < PAGE_SIZE as usize
                    || (total > 0 && collected >= total)
                    || page_no >= MAX_PAGES
                {
                    break;
                }
                page_no += 1;
            }
        }
        Ok(out)
    }

    async fn test_connection(
        &self,
        source: &RegistrySource,
        password: Option<&str>,
    ) -> Result<String, PortError> {
        let base = source.server_url.trim_end_matches('/').to_string();
        let token = self.auth_token(source, password).await?;
        match self.list_namespaces(&base, token.as_deref()).await {
            Ok(namespaces) => {
                let labels: Vec<String> = namespaces
                    .iter()
                    .map(|ns| display_namespace(ns))
                    .collect();
                Ok(format!(
                    "连接成功：Nacos 可访问，发现 {} 个命名空间（{}）",
                    namespaces.len(),
                    labels.join(", ")
                ))
            }
            Err(namespaces_err) => {
                // Some Nacos-compatible servers do not expose the console
                // namespace endpoint; probe the public service catalog.
                let params: Vec<(&str, String)> = vec![
                    ("hasIpCount", "false".to_string()),
                    ("withInstances", "false".to_string()),
                    ("pageNo", "1".to_string()),
                    ("pageSize", "1".to_string()),
                ];
                let json = self
                    .get_json(
                        &format!("{base}/nacos/v1/ns/catalog/services"),
                        &params,
                        token.as_deref(),
                    )
                    .await
                    .map_err(|probe_err| {
                        PortError::Cloud(format!(
                            "nacos connection test failed: {namespaces_err}; fallback probe failed: {probe_err}"
                        ))
                    })?;
                let count = json["count"].as_u64().unwrap_or(0);
                Ok(format!(
                    "连接成功：Nacos 可访问（public 命名空间共 {count} 个服务）"
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_source() -> RegistrySource {
        let now = Utc::now();
        RegistrySource {
            id: "reg-1".into(),
            name: "nacos-dev".into(),
            provider: "nacos".into(),
            server_url: "http://127.0.0.1:8848".into(),
            username: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn parses_namespaces_and_normalizes_public() {
        let json = serde_json::json!({
            "code": 200,
            "data": [
                { "namespace": "", "namespaceShowName": "public" },
                { "namespace": "dev", "namespaceShowName": "开发" },
                { "namespace": "prod" }
            ]
        });
        let namespaces = parse_namespaces(&json);
        assert_eq!(namespaces, vec!["", "dev", "prod"]);

        let public_named = serde_json::json!({
            "data": [ { "namespace": "public" }, { "namespace": "dev" } ]
        });
        assert_eq!(parse_namespaces(&public_named), vec!["", "dev"]);

        let empty = serde_json::json!({});
        assert_eq!(parse_namespaces(&empty), vec![""]);
    }

    #[test]
    fn parses_services_fixture() {
        let json = serde_json::json!({
            "count": 2,
            "serviceList": [
                { "name": "order-service", "groupName": "DEFAULT_GROUP", "ipCount": 2 },
                { "name": "user-service", "groupName": "DEFAULT_GROUP" },
                { "name": "", "groupName": "DEFAULT_GROUP" }
            ]
        });
        let services = parse_services(&json, "DEFAULT_GROUP");
        assert_eq!(services.len(), 2);
        assert_eq!(services[0], ("DEFAULT_GROUP".to_string(), "order-service".to_string()));
    }

    #[test]
    fn parses_v1_instances_fixture() {
        let json = serde_json::json!({
            "name": "DEFAULT_GROUP@@order-service",
            "hosts": [
                {
                    "ip": "10.0.0.5",
                    "port": 8080,
                    "valid": true,
                    "healthy": true,
                    "enabled": true,
                    "weight": 1.0,
                    "clusterName": "DEFAULT",
                    "metadata": { "version": "1.2.3", "weight": 5 }
                },
                {
                    "ip": "10.0.0.6",
                    "port": 8080,
                    "healthy": false,
                    "enabled": true,
                    "metadata": {}
                }
            ]
        });
        let instances =
            parse_instances(&json, &sample_source(), "dev", "order-service", "DEFAULT_GROUP")
                .unwrap();
        assert_eq!(instances.len(), 2);
        let first = &instances[0];
        assert_eq!(first.registry_id, "reg-1");
        assert_eq!(first.namespace, "dev");
        assert_eq!(first.service, "order-service");
        assert_eq!(first.ip, "10.0.0.5");
        assert_eq!(first.port, 8080);
        assert!(first.healthy);
        assert_eq!(first.metadata.get("version").map(String::as_str), Some("1.2.3"));
        assert_eq!(first.metadata.get("weight").map(String::as_str), Some("5"));
        assert!(!instances[1].healthy);
        assert_eq!(instances[1].cluster, "DEFAULT");
    }

    #[test]
    fn parses_v2_wrapped_instances_and_default_namespace() {
        let json = serde_json::json!({
            "code": 0,
            "message": "success",
            "data": { "hosts": [ { "ip": "10.0.0.9", "port": 9090, "healthy": true, "enabled": true } ] }
        });
        let source = sample_source();
        let instances = parse_instances(&json, &source, "", "svc", "G1").unwrap();
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0].namespace, "public");
        assert_eq!(instances[0].group, "G1");
    }

    #[test]
    fn missing_hosts_is_an_error() {
        let json = serde_json::json!({ "code": 500, "message": "err" });
        let source = sample_source();
        assert!(parse_instances(&json, &source, "dev", "svc", "g").is_err());
    }
}

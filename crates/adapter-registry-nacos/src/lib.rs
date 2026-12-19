//! Nacos registry adapter using the v1 OpenAPI:
//! - POST /nacos/v1/auth/login (optional username/password)
//! - GET  /nacos/v1/ns/catalog/services (paged service list)
//! - GET  /nacos/v1/ns/instance/list   (instances of one service)

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::Utc;
use cloud_common::http_client;
use domain::{RegistrySource, ServiceInstance};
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
    let namespace = if source.namespace.is_empty() {
        "public".to_string()
    } else {
        source.namespace.clone()
    };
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
        let token = match &source.username {
            Some(username) if !username.trim().is_empty() => {
                let password = password.ok_or_else(|| {
                    PortError::Cloud("nacos password is missing from the vault".into())
                })?;
                Some(self.login(&base, username, password).await?)
            }
            _ => None,
        };

        // 1. list services in the namespace/group (paged)
        let mut services: Vec<(String, String)> = Vec::new();
        let mut page_no = 1u64;
        loop {
            let mut params: Vec<(&str, String)> = vec![
                ("hasIpCount", "false".to_string()),
                ("withInstances", "false".to_string()),
                ("pageNo", page_no.to_string()),
                ("pageSize", PAGE_SIZE.to_string()),
            ];
            if !source.namespace.is_empty() {
                params.push(("namespaceId", source.namespace.clone()));
            }
            if !source.group.is_empty() {
                params.push(("groupName", source.group.clone()));
            }
            let json = self
                .get_json(
                    &format!("{base}/nacos/v1/ns/catalog/services"),
                    &params,
                    token.as_deref(),
                )
                .await?;
            let batch = parse_services(&json, &source.group);
            let count = json["count"].as_u64().unwrap_or(services.len() as u64 + batch.len() as u64);
            if batch.is_empty() {
                break;
            }
            services.extend(batch);
            if services.len() as u64 >= count || page_no >= MAX_PAGES {
                break;
            }
            page_no += 1;
        }

        // 2. fetch instances for each service
        let mut out = Vec::new();
        for (group, service) in &services {
            let mut params: Vec<(&str, String)> = vec![
                ("serviceName", service.clone()),
                ("groupName", group.clone()),
                ("healthyOnly", "false".to_string()),
            ];
            if !source.namespace.is_empty() {
                params.push(("namespaceId", source.namespace.clone()));
            }
            let json = self
                .get_json(
                    &format!("{base}/nacos/v1/ns/instance/list"),
                    &params,
                    token.as_deref(),
                )
                .await?;
            let mut instances = parse_instances(&json, source, service, group)?;
            out.append(&mut instances);
        }
        Ok(out)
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
            namespace: "dev".into(),
            group: "DEFAULT_GROUP".into(),
            username: None,
            created_at: now,
            updated_at: now,
        }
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
        let instances = parse_instances(&json, &sample_source(), "order-service", "DEFAULT_GROUP").unwrap();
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
        let mut source = sample_source();
        source.namespace = String::new();
        let instances = parse_instances(&json, &source, "svc", "G1").unwrap();
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0].namespace, "public");
        assert_eq!(instances[0].group, "G1");
    }

    #[test]
    fn missing_hosts_is_an_error() {
        let json = serde_json::json!({ "code": 500, "message": "err" });
        assert!(parse_instances(&json, &sample_source(), "svc", "g").is_err());
    }
}

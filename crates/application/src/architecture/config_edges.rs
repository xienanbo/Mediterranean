use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use domain::{
    CloudInstance, CloudResource, Host, RegistryConfig, ServiceInstance, TopologyGraph,
};
use serde_json::Value;

use super::graph::{edge, jstr, jvalue_to_string, resource_node_id};



// ---------------------------------------------------------------------------
// Nacos config -> ECS/middleware reference edges
// ---------------------------------------------------------------------------

pub(super) fn strip_port_token(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_matches('"').to_lowercase();
    if let Some((host, _)) = trimmed.rsplit_once(':') {
        if host.contains('.') && !host.contains(' ') {
            return host.to_string();
        }
    }
    trimmed
}

pub(super) fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(jvalue_to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

pub(super) fn is_ipv4_token(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

pub(super) fn push_host_token(buffer: &mut String, out: &mut BTreeSet<String>) {
    if buffer.is_empty() {
        return;
    }
    let raw = buffer
        .trim_matches(|c| c == '.' || c == '-')
        .to_ascii_lowercase();
    buffer.clear();
    if raw.len() < 4 || raw.len() > 80 || !raw.contains('.') || raw.contains("..") {
        return;
    }
    if raw.matches('.').count() < 2 {
        return;
    }
    if raw.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return;
    }
    let last = raw.rsplit('.').next().unwrap_or("");
    if last.len() < 2 || !last.chars().all(|c| c.is_ascii_alphabetic()) {
        return;
    }
    if ["com.", "org.", "java.", "javax."]
        .iter()
        .any(|prefix| raw.starts_with(prefix))
    {
        return;
    }
    if [
        ".yml", ".yaml", ".xml", ".java", ".class", ".properties", ".json", ".html", ".css",
        ".js", ".conf", ".txt", ".md", ".jar",
    ]
    .iter()
    .any(|suffix| raw.ends_with(suffix))
    {
        return;
    }
    out.insert(raw);
}

pub(crate) fn extract_host_tokens(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut buffer = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
            buffer.push(ch);
        } else {
            push_host_token(&mut buffer, &mut out);
        }
    }
    push_host_token(&mut buffer, &mut out);
    out
}

pub(super) async fn resolve_config_hostnames(configs: &[RegistryConfig]) -> BTreeMap<String, Vec<String>> {
    let mut tokens = BTreeSet::new();
    for config in configs {
        tokens.extend(extract_host_tokens(&config.content));
    }
    let mut result = BTreeMap::new();
    let mut tasks = tokio::task::JoinSet::new();
    for host in tokens.into_iter().take(80) {
        tasks.spawn(async move {
            let ips = match tokio::time::timeout(
                Duration::from_millis(800),
                tokio::net::lookup_host((host.as_str(), 0u16)),
            )
            .await
            {
                Ok(Ok(addrs)) => {
                    let set: BTreeSet<String> =
                        addrs.map(|addr| addr.ip().to_string()).collect();
                    set.into_iter().collect::<Vec<_>>()
                }
                _ => Vec::new(),
            };
            (host, ips)
        });
    }
    while let Some(res) = tasks.join_next().await {
        if let Ok((host, ips)) = res {
            if !ips.is_empty() {
                result.insert(host, ips);
            }
        }
    }
    result
}

pub(super) fn strip_config_extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or_else(|| name.to_string())
}

/// Add `uses_middleware` edges derived from Nacos config contents:
/// configs are associated to services by Data ID prefix (e.g. `device-dev.yml`
/// → service `device`; shared `application-*.yml` applies to services without
/// their own config) and to middleware (RDS/DCS/RocketMQ) by endpoint
/// references (IP / domain names / resolved hostnames).
pub(crate) fn attach_config_reference_edges(
    graph: &mut TopologyGraph,
    cloud_instances: &[CloudInstance],
    cloud_resources: &[CloudResource],
    hosts: &[Host],
    service_instances: &[ServiceInstance],
    configs: &[RegistryConfig],
    resolved_hosts: &BTreeMap<String, Vec<String>>,
) {
    if configs.is_empty() || service_instances.is_empty() {
        return;
    }
    let mut dcs_targets: BTreeMap<String, String> = BTreeMap::new();
    for resource in cloud_resources {
        if resource.resource_type == "dcs" {
            let iid = jstr(&resource.data, "instance_id")
                .unwrap_or_else(|| resource.resource_id.clone());
            dcs_targets.insert(iid, resource_node_id(resource));
        }
    }
    // identifier token -> middleware node ids
    let mut identifier_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut add_identifier = |token: String, node_id: &str| {
        let token = token.trim().trim_matches('"').to_lowercase();
        if !token.is_empty() {
            identifier_map
                .entry(token)
                .or_default()
                .insert(node_id.to_string());
        }
    };
    for resource in cloud_resources {
        let node_id = resource_node_id(resource);
        match resource.resource_type.as_str() {
            "dcs" => {
                for value in [
                    jstr(&resource.data, "ip"),
                    jstr(&resource.data, "domain_name"),
                    jstr(&resource.data, "domainName"),
                    jstr(&resource.data, "instance_id"),
                ]
                .into_iter()
                .flatten()
                {
                    add_identifier(value, &node_id);
                }
            }
            "dcs_node" => {
                let iid = jstr(&resource.data, "instance_id").unwrap_or_default();
                if let Some(target) = dcs_targets.get(&iid) {
                    if let Some(ip) = jstr(&resource.data, "node_ip") {
                        add_identifier(ip, target);
                    }
                }
            }
            "rds" => {
                for ip in string_array(resource.data.get("private_ips")) {
                    add_identifier(ip, &node_id);
                }
                for ip in string_array(resource.data.get("public_ips")) {
                    add_identifier(ip, &node_id);
                }
                for name in string_array(resource.data.get("private_dns_names")) {
                    add_identifier(name, &node_id);
                }
                if let Some(id) = jstr(&resource.data, "id") {
                    add_identifier(id, &node_id);
                }
            }
            "rocketmq" => {
                for key in ["grpc_address", "namesrv_address", "broker_address"] {
                    if let Some(raw) = jstr(&resource.data, key) {
                        for part in raw.split(',') {
                            let token = strip_port_token(part);
                            if token.contains(':') {
                                // CIDR style (broker_address) is not an endpoint token.
                                continue;
                            }
                            add_identifier(token, &node_id);
                        }
                    }
                }
                if let Some(raw) = jstr(&resource.data, "cross_vpc_info") {
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                        for (ip, entry) in map {
                            add_identifier(ip, &node_id);
                            if let Some(advertised) = entry.get("advertised_ip").and_then(jvalue_to_string) {
                                add_identifier(advertised, &node_id);
                            }
                        }
                    }
                }
                if let Some(id) = jstr(&resource.data, "instance_id") {
                    add_identifier(id, &node_id);
                }
            }
            _ => {}
        }
    }
    if identifier_map.is_empty() {
        return;
    }
    let ip_to_middleware: BTreeMap<String, BTreeSet<String>> = identifier_map
        .iter()
        .filter(|(token, _)| is_ipv4_token(token))
        .map(|(token, nodes)| (token.clone(), nodes.clone()))
        .collect();

    let mut ip_to_server: BTreeMap<String, String> = BTreeMap::new();
    for instance in cloud_instances {
        let node_id = format!(
            "cloud_instance:{}:{}",
            instance.account_id, instance.instance_id
        );
        if let Some(ip) = &instance.private_ip {
            ip_to_server
                .entry(ip.clone())
                .or_insert_with(|| node_id.clone());
        }
        if let Some(ip) = &instance.public_ip {
            ip_to_server.entry(ip.clone()).or_insert(node_id);
        }
    }
    for host in hosts {
        ip_to_server
            .entry(host.address.clone())
            .or_insert_with(|| format!("host:{}", host.id));
    }
    let mut service_servers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for service in service_instances {
        if let Some(server) = ip_to_server.get(&service.ip) {
            service_servers
                .entry(service.service.to_lowercase())
                .or_default()
                .insert(server.clone());
        }
    }
    if service_servers.is_empty() {
        return;
    }

    // Classify configs into service-specific and shared configs.
    let mut config_targets: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut specific_services: BTreeSet<String> = BTreeSet::new();
    let mut shared_indices: Vec<usize> = Vec::new();
    for (idx, config) in configs.iter().enumerate() {
        let lower = config.data_id.to_lowercase();
        let stem = strip_config_extension(&lower);
        let first = stem.split('-').next().unwrap_or("");
        if matches!(
            first,
            "application" | "bootstrap" | "common" | "global" | "default" | "shared"
        ) {
            shared_indices.push(idx);
            continue;
        }
        for (service, servers) in &service_servers {
            if stem == *service
                || stem.starts_with(&format!("{service}-"))
                || lower.starts_with(&format!("{service}-"))
            {
                specific_services.insert(service.clone());
                config_targets
                    .entry(idx)
                    .or_default()
                    .extend(servers.iter().cloned());
            }
        }
    }
    if !shared_indices.is_empty() {
        let mut shared_targets = BTreeSet::new();
        for (service, servers) in &service_servers {
            if !specific_services.contains(service) {
                shared_targets.extend(servers.iter().cloned());
            }
        }
        if !shared_targets.is_empty() {
            for idx in shared_indices {
                config_targets
                    .entry(idx)
                    .or_default()
                    .extend(shared_targets.iter().cloned());
            }
        }
    }
    let mut pending: Vec<(String, String, String)> = Vec::new();
    for (idx, targets) in config_targets {
        let config = &configs[idx];
        let content_lower = config.content.to_lowercase();
        let mut referenced: BTreeSet<String> = BTreeSet::new();
        for (identifier, nodes) in &identifier_map {
            if content_lower.contains(identifier) {
                referenced.extend(nodes.iter().cloned());
            }
        }
        for token in extract_host_tokens(&config.content) {
            if let Some(ips) = resolved_hosts.get(&token) {
                for ip in ips {
                    if let Some(nodes) = ip_to_middleware.get(&ip.to_lowercase()) {
                        referenced.extend(nodes.iter().cloned());
                    }
                }
            }
        }
        if referenced.is_empty() {
            continue;
        }
        for source in &targets {
            for target in &referenced {
                if source != target {
                    pending.push((source.clone(), target.clone(), config.data_id.clone()));
                }
            }
        }
        // Middleware → middleware references within the same config are rare,
        // but if a config explicitly references two middleware endpoints the
        // relation is kept as `middleware_link` so the UI can draw it too.
        // (Not generated here to avoid speculative links between unrelated
        // middleware that merely co-occur in one config.)
    }
    let mut seen: BTreeSet<(String, String, String)> = graph
        .edges
        .iter()
        .map(|e| (e.source.clone(), e.target.clone(), e.kind.clone()))
        .collect();
    for (source, target, config_id) in pending {
        let key = (source.clone(), target.clone(), "uses_middleware".to_string());
        if seen.insert(key) {
            graph.edges.push(edge(
                &source,
                &target,
                "uses_middleware",
                Some(format!("config:{config_id}")),
            ));
        }
    }
}

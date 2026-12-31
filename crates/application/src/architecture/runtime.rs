use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use domain::{
    ArchitectureRuntime, CloudResource, Host, NodeMetricSample, PolicyCheckInput, PolicyDecision,
    TopologyTraffic,
};
use serde_json::Value;

use crate::{App, AppError};

use super::graph::{id_of, jarr, jstr, jvalue_to_string, resource_node_id};

// ---------------------------------------------------------------------------
// Runtime metrics & traffic collection
// ---------------------------------------------------------------------------

pub(super) fn split_host_port(endpoint: &str) -> Option<(String, u16)> {
    let endpoint = endpoint.trim();
    if endpoint.is_empty() {
        return None;
    }
    let (host, port) = endpoint.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host = host.split('%').next().unwrap_or(host).trim();
    if host.is_empty() {
        None
    } else {
        Some((host.to_string(), port))
    }
}

pub(super) fn port_from_value(value: &Value) -> Option<u16> {
    match value {
        Value::Number(n) => n.as_u64().and_then(|v| u16::try_from(v).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    }
}

#[derive(Clone)]
pub(super) struct ToolRef {
    pub(super) node_id: String,
    pub(super) label: String,
}

#[derive(Default)]
pub(super) struct ToolIndex {
    exact: BTreeMap<(String, u16), ToolRef>,
    by_ip: BTreeMap<String, ToolRef>,
}

impl ToolIndex {
    pub(super) fn add_ip(&mut self, ip: &str, tool: &ToolRef) {
        if !ip.trim().is_empty() {
            self.by_ip
                .entry(ip.trim().to_string())
                .or_insert_with(|| tool.clone());
        }
    }
    pub(super) fn add_exact(&mut self, ip: &str, port: u16, tool: &ToolRef) {
        if !ip.trim().is_empty() && port > 0 {
            self.exact
                .insert((ip.trim().to_string(), port), tool.clone());
        }
    }
    pub(super) fn lookup(&self, ip: &str, port: u16) -> Option<&ToolRef> {
        self.exact
            .get(&(ip.to_string(), port))
            .or_else(|| self.by_ip.get(ip))
    }
}

/// Map TCP peer endpoints to cloud middleware/tool nodes (RDS/DCS/RocketMQ/ELB)
/// using endpoints recorded in synced resource details.
pub(super) fn build_tool_index(resources: &[CloudResource]) -> ToolIndex {
    let mut index = ToolIndex::default();
    let mut dcs_targets: BTreeMap<String, ToolRef> = BTreeMap::new();
    for resource in resources {
        if resource.resource_type == "dcs" {
            let instance_id = jstr(&resource.data, "instance_id")
                .unwrap_or_else(|| resource.resource_id.clone());
            dcs_targets.insert(
                instance_id,
                ToolRef {
                    node_id: resource_node_id(resource),
                    label: format!("Redis {}", resource.name),
                },
            );
        }
    }
    for resource in resources {
        let node_id = resource_node_id(resource);
        match resource.resource_type.as_str() {
            "rds" => {
                let engine = resource
                    .data
                    .pointer("/datastore/type")
                    .and_then(jvalue_to_string)
                    .unwrap_or_else(|| "RDS".to_string());
                let port = resource
                    .data
                    .get("port")
                    .and_then(port_from_value)
                    .unwrap_or(3306);
                let tool = ToolRef {
                    node_id,
                    label: format!("{engine} {}:{}", resource.name, port),
                };
                if let Some(list) = resource.data.get("private_ips").and_then(|v| v.as_array()) {
                    for ip in list.iter().filter_map(jvalue_to_string) {
                        index.add_exact(&ip, port, &tool);
                        index.add_ip(&ip, &tool);
                    }
                }
            }
            "dcs" => {
                let ip = jstr(&resource.data, "ip").unwrap_or_default();
                let port = resource
                    .data
                    .get("port")
                    .and_then(port_from_value)
                    .unwrap_or(6379);
                let tool = ToolRef {
                    node_id,
                    label: format!("Redis {}:{}", resource.name, port),
                };
                index.add_exact(&ip, port, &tool);
                index.add_ip(&ip, &tool);
            }
            "dcs_node" => {
                let instance_id = jstr(&resource.data, "instance_id").unwrap_or_default();
                if let Some(target) = dcs_targets.get(&instance_id) {
                    let ip = jstr(&resource.data, "node_ip").unwrap_or_default();
                    let port = resource
                        .data
                        .get("node_port")
                        .and_then(port_from_value)
                        .unwrap_or(6379);
                    let tool = ToolRef {
                        node_id: target.node_id.clone(),
                        label: format!("{}:{}", target.label, port),
                    };
                    index.add_exact(&ip, port, &tool);
                    index.add_ip(&ip, &tool);
                }
            }
            "rocketmq" => {
                let tool = ToolRef {
                    node_id,
                    label: format!("RocketMQ {}", resource.name),
                };
                if let Some(raw) = jstr(&resource.data, "cross_vpc_info") {
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) {
                        for (key_ip, entry) in map {
                            let ip = entry
                                .get("advertised_ip")
                                .and_then(jvalue_to_string)
                                .unwrap_or_else(|| key_ip.clone());
                            if let Some(port) = entry.get("broker_port").and_then(port_from_value) {
                                index.add_exact(&ip, port, &tool);
                            }
                            if let Some(port) = entry.get("namesrv_port").and_then(port_from_value) {
                                index.add_exact(&ip, port, &tool);
                            }
                            index.add_ip(&ip, &tool);
                        }
                    }
                }
                if let Some(addrs) = jstr(&resource.data, "grpc_address") {
                    for part in addrs.split(',') {
                        if let Some((ip, port)) = split_host_port(part) {
                            index.add_exact(&ip, port, &tool);
                            index.add_ip(&ip, &tool);
                        }
                    }
                }
            }
            "elb" => {
                let vip = jstr(&resource.data, "vip_address").unwrap_or_default();
                let tool = ToolRef {
                    node_id,
                    label: format!("ELB {}", resource.name),
                };
                index.add_ip(&vip, &tool);
            }
            _ => {}
        }
    }
    // Listener ports on ELB VIPs map to the ELB node.
    let elb_vips: BTreeMap<String, (String, ToolRef)> = resources
        .iter()
        .filter(|r| r.resource_type == "elb")
        .filter_map(|r| {
            let vip = jstr(&r.data, "vip_address")?;
            Some((
                r.resource_id.clone(),
                (
                    vip,
                    ToolRef {
                        node_id: resource_node_id(r),
                        label: format!("ELB {}", r.name),
                    },
                ),
            ))
        })
        .collect();
    for resource in resources {
        if resource.resource_type != "listener" {
            continue;
        }
        let Some(port) = resource.data.get("protocol_port").and_then(port_from_value) else {
            continue;
        };
        let mut lb_ids: Vec<String> = jarr(&resource.data, "loadbalancers")
            .iter()
            .filter_map(|v| id_of(v))
            .collect();
        if let Some(id) = jstr(&resource.data, "loadbalancer_id") {
            lb_ids.push(id);
        }
        for lb_id in lb_ids {
            if let Some((vip, tool)) = elb_vips.get(&lb_id) {
                index.add_exact(vip, port, tool);
                index.add_ip(vip, tool);
            }
        }
    }
    index
}

struct HostSocketSample {
    local: String,
    peer: String,
    tx_bps: f64,
    rx_bps: f64,
}

fn sockets_from_runtime(value: &Value) -> Vec<HostSocketSample> {
    value["sockets"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(HostSocketSample {
                        local: item["local"].as_str()?.to_string(),
                        peer: item["peer"].as_str()?.to_string(),
                        tx_bps: item["tx_bps"].as_f64().unwrap_or(0.0),
                        rx_bps: item["rx_bps"].as_f64().unwrap_or(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

struct FlowAccum {
    connections: u64,
    out_bps: f64,
    in_bps: f64,
    labels: BTreeSet<String>,
}

pub(super) fn short_message(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let cut: String = text.chars().take(max).collect();
        format!("{cut}…")
    }
}

impl App {
    /// Collect current runtime metrics and live traffic for the architecture
    /// view. Cloud metrics come from provider monitor APIs; instance↔instance
    /// and instance↔middleware traffic comes from SSH TCP socket sampling on
    /// configured hosts (bounded concurrency). The snapshot is cached in memory.
    pub async fn get_architecture_runtime(self: Arc<Self>) -> Result<ArchitectureRuntime, AppError> {
        let graph = self.get_architecture_graph().await?;
        let cloud_instances = self.cloud_store.list_instances(None).await?;
        let cloud_resources = self.cloud_store.list_resources(None).await?;
        let hosts: Vec<Host> = self
            .hosts
            .list()
            .await?
            .into_iter()
            .filter(|host| host.has_credentials())
            .collect();
        let service_instances = self.registry_store.list_instances(None).await?;
        let (cloud_metrics, mut warnings) = self.collect_cloud_instance_metrics().await;
        let now = Utc::now();
        let mut metrics: Vec<NodeMetricSample> = cloud_metrics
            .into_iter()
            .map(|sample| NodeMetricSample {
                node_id: format!(
                    "cloud_instance:{}:{}",
                    sample.account_id, sample.instance_id
                ),
                source: format!("{}-ces", sample.provider),
                cpu_percent: sample.cpu_percent,
                memory_percent: sample.memory_percent,
                memory_used_kb: None,
                memory_total_kb: None,
                connections: sample.connections,
                disk_read_bps: sample.disk_read_bps,
                disk_write_bps: sample.disk_write_bps,
                net_rx_bps: sample.net_rx_bps,
                net_tx_bps: sample.net_tx_bps,
                collected_at: sample.collected_at,
            })
            .collect();
        let cloud_metric_nodes: BTreeSet<String> =
            metrics.iter().map(|m| m.node_id.clone()).collect();

        let mut cloud_by_ip: BTreeMap<String, String> = BTreeMap::new();
        for instance in &cloud_instances {
            let node_id = format!(
                "cloud_instance:{}:{}",
                instance.account_id, instance.instance_id
            );
            if let Some(ip) = &instance.private_ip {
                cloud_by_ip
                    .entry(ip.clone())
                    .or_insert_with(|| node_id.clone());
            }
            if let Some(ip) = &instance.public_ip {
                cloud_by_ip
                    .entry(ip.clone())
                    .or_insert_with(|| node_id.clone());
            }
        }
        let mut host_by_ip: BTreeMap<String, String> = BTreeMap::new();
        for host in &hosts {
            host_by_ip
                .entry(host.address.clone())
                .or_insert_with(|| format!("host:{}", host.id));
        }
        let mut cloud_of_host: BTreeMap<String, String> = BTreeMap::new();
        for edge in &graph.edges {
            if edge.kind == "hosted_on" && edge.source.starts_with("cloud_instance:") {
                cloud_of_host
                    .entry(edge.target.clone())
                    .or_insert_with(|| edge.source.clone());
            }
        }
        let mut service_targets: BTreeMap<(String, u16), (String, String)> = BTreeMap::new();
        for service in &service_instances {
            let Some(server_node) = cloud_by_ip
                .get(&service.ip)
                .or_else(|| host_by_ip.get(&service.ip))
                .cloned()
            else {
                continue;
            };
            let label = format!("{}:{}", service.service, service.port);
            let entry = service_targets
                .entry((service.ip.clone(), service.port))
                .or_insert_with(|| (server_node, String::new()));
            if !entry.1.split(", ").any(|existing| existing == label) {
                if entry.1.is_empty() {
                    entry.1 = label;
                } else {
                    entry.1.push_str(", ");
                    entry.1.push_str(&label);
                }
            }
        }
        let tool_index = build_tool_index(&cloud_resources);

        let mut host_sockets: Vec<(String, Vec<HostSocketSample>)> = Vec::new();
        let mut sampled_source_nodes: BTreeSet<String> = BTreeSet::new();
        let script = super::snapshot::SCRIPT;
        let mut sample_hosts: Vec<Host> = Vec::new();
        for host in &hosts {
            let decision = self.check_policy(&PolicyCheckInput {
                command: script.to_string(),
                host_name: Some(host.name.clone()),
                host_tags: host.tags.clone(),
            });
            if !matches!(decision, PolicyDecision::Allow) {
                warnings.push(format!("主机 {} 运行时快照被策略限制，已跳过", host.name));
                continue;
            }
            sample_hosts.push(host.clone());
        }
        const MAX_HOST_SAMPLES: usize = 6;
        let mut sample_set = tokio::task::JoinSet::new();
        let mut pending_hosts = sample_hosts.into_iter();
        let mut host_results: Vec<(
            Host,
            Result<Result<Value, AppError>, tokio::time::error::Elapsed>,
        )> = Vec::new();
        loop {
            while sample_set.len() < MAX_HOST_SAMPLES {
                let Some(host) = pending_hosts.next() else {
                    break;
                };
                let app = self.clone();
                let host_id = host.id.clone();
                sample_set.spawn(async move {
                    let result = tokio::time::timeout(
                        Duration::from_secs(10),
                        super::snapshot::collect(app.as_ref(), &host_id),
                    )
                    .await;
                    (host, result)
                });
            }
            match sample_set.join_next().await {
                Some(Ok((host, result))) => host_results.push((host, result)),
                Some(Err(err)) => {
                    warnings.push(format!("主机运行时采样任务异常：{err}"));
                }
                None => break,
            }
        }
        host_results.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        for (host, result) in host_results {
            let host_node_id = format!("host:{}", host.id);
            match result {
                Ok(Ok(value)) => {
                    let memory = &value["memory"];
                    let sample = NodeMetricSample {
                        node_id: host_node_id.clone(),
                        source: "host-ssh".to_string(),
                        cpu_percent: value["cpu_percent"].as_f64(),
                        memory_percent: memory["used_percent"].as_f64(),
                        memory_used_kb: memory["used_kb"].as_u64(),
                        memory_total_kb: memory["total_kb"].as_u64(),
                        connections: value["connections"].as_u64(),
                        disk_read_bps: value["disk_read_bytes_per_sec"].as_f64(),
                        disk_write_bps: value["disk_write_bytes_per_sec"].as_f64(),
                        net_rx_bps: value["net_rx_bytes_per_sec"].as_f64(),
                        net_tx_bps: value["net_tx_bytes_per_sec"].as_f64(),
                        collected_at: Utc::now(),
                    };
                    metrics.push(sample.clone());
                    if let Some(linked) = cloud_of_host.get(&host_node_id) {
                        if !cloud_metric_nodes.contains(linked) {
                            let mut clone = sample.clone();
                            clone.node_id = linked.clone();
                            metrics.push(clone);
                        }
                    }
                    let source_node = cloud_of_host
                        .get(&host_node_id)
                        .cloned()
                        .unwrap_or_else(|| host_node_id.clone());
                    sampled_source_nodes.insert(source_node.clone());
                    host_sockets.push((source_node, sockets_from_runtime(&value)));
                }
                Ok(Err(err)) => warnings.push(format!(
                    "主机 {} 运行时采样失败：{}",
                    host.name,
                    short_message(&err.to_string(), 140)
                )),
                Err(_) => warnings.push(format!("主机 {} 运行时采样超时", host.name)),
            }
        }
        if hosts.is_empty() {
            warnings.push(
                "未配置主机，暂无实例间/中间件流量（实时流量需通过 SSH 主机采集）".to_string(),
            );
        }

        let mut flow_map: BTreeMap<(String, String, String), FlowAccum> = BTreeMap::new();
        for (source_node, sockets) in host_sockets {
            for sock in sockets {
                let Some((local_ip, _local_port)) = split_host_port(&sock.local) else {
                    continue;
                };
                let Some((peer_ip, peer_port)) = split_host_port(&sock.peer) else {
                    continue;
                };
                if peer_ip == local_ip || peer_ip.starts_with("127.") || peer_ip == "::1" {
                    continue;
                }
                let mut resolved: Option<(String, &'static str, Option<String>)> = None;
                if let Some((target_node, service_label)) =
                    service_targets.get(&(peer_ip.clone(), peer_port))
                {
                    if target_node != &source_node {
                        resolved = Some((
                            target_node.clone(),
                            "service_call",
                            Some(service_label.clone()),
                        ));
                    }
                } else if let Some(target_node) = cloud_by_ip
                    .get(&peer_ip)
                    .or_else(|| host_by_ip.get(&peer_ip))
                {
                    if target_node != &source_node {
                        resolved = Some((target_node.clone(), "service_call", None));
                    }
                } else if let Some(tool) = tool_index.lookup(&peer_ip, peer_port) {
                    resolved = Some((
                        tool.node_id.clone(),
                        "tool_traffic",
                        Some(tool.label.clone()),
                    ));
                }
                let Some((target_node, kind, label)) = resolved else {
                    continue;
                };
                // If both ends are sampled hosts, keep one side of the TCP pair
                // (the lexicographically smaller node id) to avoid double edges.
                if sampled_source_nodes.contains(&target_node) && source_node > target_node {
                    continue;
                }
                let entry = flow_map
                    .entry((source_node.clone(), target_node, kind.to_string()))
                    .or_insert_with(|| FlowAccum {
                        connections: 0,
                        out_bps: 0.0,
                        in_bps: 0.0,
                        labels: BTreeSet::new(),
                    });
                entry.connections += 1;
                entry.out_bps += sock.tx_bps;
                entry.in_bps += sock.rx_bps;
                if let Some(label) = label {
                    entry.labels.insert(label);
                }
            }
        }
        let mut traffic: Vec<TopologyTraffic> = flow_map
            .into_iter()
            .map(|((source, target, kind), acc)| TopologyTraffic {
                source,
                target,
                kind,
                connections: acc.connections,
                out_bps: (acc.out_bps * 100.0).round() / 100.0,
                in_bps: (acc.in_bps * 100.0).round() / 100.0,
                label: if acc.labels.is_empty() {
                    None
                } else {
                    Some(acc.labels.into_iter().collect::<Vec<_>>().join(" / "))
                },
            })
            .collect();
        traffic.sort_by(|a, b| {
            (b.out_bps + b.in_bps)
                .partial_cmp(&(a.out_bps + a.in_bps))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let runtime = ArchitectureRuntime {
            metrics,
            traffic,
            collected_at: now,
            warnings,
        };
        if let Ok(mut cache) = self.architecture_runtime_cache.write() {
            *cache = Some(runtime.clone());
        }
        Ok(runtime)
    }
}

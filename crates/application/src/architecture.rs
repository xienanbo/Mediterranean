use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use domain::{
    CloudAccount, CloudInstance, CloudResource, Host, RegistrySource, ServiceInstance,
    TopologyEdge, TopologyGraph, TopologyNode,
};
use serde_json::Value;

use crate::cloud::link_instance_to_host;
use crate::{App, AppError};

fn node(
    id: String,
    kind: &str,
    label: String,
    sublabel: Option<String>,
    meta: BTreeMap<String, String>,
) -> TopologyNode {
    TopologyNode {
        id,
        kind: kind.to_string(),
        label,
        sublabel,
        meta,
    }
}

fn edge(source: &str, target: &str, kind: &str, label: Option<String>) -> TopologyEdge {
    TopologyEdge {
        source: source.to_string(),
        target: target.to_string(),
        kind: kind.to_string(),
        label,
    }
}

fn insert_opt(meta: &mut BTreeMap<String, String>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        if !value.is_empty() {
            meta.insert(key.to_string(), value);
        }
    }
}

fn jstr(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(jvalue_to_string)
}

fn jvalue_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn jarr<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

fn id_of(value: &Value) -> Option<String> {
    if let Some(obj) = value.as_object() {
        for key in ["id", "eip_id", "publicip_id", "loadbalancer_id", "server_id"] {
            if let Some(v) = obj.get(key).and_then(jvalue_to_string) {
                return Some(v);
            }
        }
    }
    jvalue_to_string(value)
}

fn join_ids(value: &Value, key: &str) -> Option<String> {
    let parts: Vec<String> = jarr(value, key).iter().filter_map(|v| id_of(v)).collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(","))
    }
}

fn join_values(value: &Value, key: &str) -> Option<String> {
    let parts: Vec<String> = jarr(value, key).iter().filter_map(|v| jvalue_to_string(v)).collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(","))
    }
}

fn resource_kind(resource_type: &str) -> String {
    format!("cloud_{resource_type}")
}

fn resource_node_id(resource: &CloudResource) -> String {
    format!(
        "cloud_{}:{}:{}",
        resource.resource_type, resource.account_id, resource.resource_id
    )
}

fn resource_node_label(resource: &CloudResource) -> (Option<String>, BTreeMap<String, String>) {
    let mut meta = BTreeMap::new();
    let data = &resource.data;
    let sublabel = match resource.resource_type.as_str() {
        "evs" => {
            insert_opt(&mut meta, "size", jstr(data, "size").map(|v| format!("{v} GiB")));
            insert_opt(&mut meta, "volume_type", jstr(data, "volume_type"));
            insert_opt(&mut meta, "availability_zone", jstr(data, "availability_zone"));
            insert_opt(&mut meta, "bootable", jstr(data, "bootable"));
            insert_opt(&mut meta, "encrypted", jstr(data, "encrypted"));
            insert_opt(&mut meta, "attached_servers", join_ids(data, "attachments"));
            insert_opt(
                &mut meta,
                "cmkid",
                data.pointer("/metadata/__system__cmkid")
                    .and_then(jvalue_to_string)
                    .or_else(|| jstr(data, "cmkid")),
            );
            jstr(data, "volume_type").map(|t| {
                format!(
                    "{} GiB · {}",
                    jstr(data, "size").unwrap_or_else(|| "?".into()),
                    t
                )
            })
        }
        "eip" => {
            insert_opt(&mut meta, "public_ip", jstr(data, "public_ip_address"));
            insert_opt(&mut meta, "bandwidth_size", jstr(data, "bandwidth_size").map(|v| format!("{v} Mbps")));
            insert_opt(&mut meta, "bandwidth_id", jstr(data, "bandwidth_id"));
            insert_opt(&mut meta, "private_ip", jstr(data, "private_ip_address"));
            insert_opt(&mut meta, "port_id", jstr(data, "port_id"));
            insert_opt(&mut meta, "type", jstr(data, "type"));
            jstr(data, "public_ip_address")
        }
        "bandwidth" => {
            insert_opt(&mut meta, "size", jstr(data, "size").map(|v| format!("{v} Mbps")));
            insert_opt(&mut meta, "share_type", jstr(data, "share_type"));
            insert_opt(&mut meta, "charge_mode", jstr(data, "charge_mode"));
            jstr(data, "size").map(|v| format!("{v} Mbps"))
        }
        "vpc" => {
            insert_opt(&mut meta, "cidr", jstr(data, "cidr"));
            insert_opt(&mut meta, "description", jstr(data, "description"));
            insert_opt(&mut meta, "enterprise_project_id", jstr(data, "enterprise_project_id"));
            jstr(data, "cidr")
        }
        "subnet" => {
            insert_opt(&mut meta, "cidr", jstr(data, "cidr"));
            insert_opt(&mut meta, "gateway_ip", jstr(data, "gateway_ip"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "availability_zone", jstr(data, "availability_zone"));
            jstr(data, "cidr")
        }
        "security_group" => {
            insert_opt(&mut meta, "description", jstr(data, "description"));
            insert_opt(&mut meta, "enterprise_project_id", jstr(data, "enterprise_project_id"));
            Some("安全组".into())
        }
        "hss_host" => {
            insert_opt(&mut meta, "agent_status", jstr(data, "agent_status"));
            insert_opt(&mut meta, "protect_status", jstr(data, "protect_status"));
            insert_opt(&mut meta, "version", jstr(data, "version"));
            insert_opt(&mut meta, "private_ip", jstr(data, "private_ip"));
            insert_opt(&mut meta, "public_ip", jstr(data, "public_ip"));
            insert_opt(&mut meta, "os_type", jstr(data, "os_type"));
            insert_opt(&mut meta, "resource_id", jstr(data, "resource_id"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "group_name", jstr(data, "group_name"));
            insert_opt(&mut meta, "policy_group_name", jstr(data, "policy_group_name"));
            insert_opt(&mut meta, "vulnerability", jstr(data, "vulnerability"));
            insert_opt(&mut meta, "baseline", jstr(data, "baseline"));
            insert_opt(&mut meta, "intrusion", jstr(data, "intrusion"));
            jstr(data, "agent_status")
        }
        "elb" => {
            insert_opt(&mut meta, "vip_address", jstr(data, "vip_address"));
            insert_opt(&mut meta, "vip_port_id", jstr(data, "vip_port_id"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "vip_subnet_id", jstr(data, "vip_subnet_cidr_id").or_else(|| jstr(data, "vip_subnet_id")));
            insert_opt(&mut meta, "provisioning_status", jstr(data, "provisioning_status"));
            insert_opt(&mut meta, "operating_status", jstr(data, "operating_status"));
            insert_opt(&mut meta, "listener_count", join_ids(data, "listeners").map(|s| s.split(',').count().to_string()));
            jstr(data, "vip_address")
        }
        "listener" => {
            insert_opt(&mut meta, "protocol", jstr(data, "protocol"));
            insert_opt(&mut meta, "protocol_port", jstr(data, "protocol_port"));
            insert_opt(&mut meta, "loadbalancers", join_ids(data, "loadbalancers"));
            insert_opt(&mut meta, "default_pool_id", jstr(data, "default_pool_id"));
            insert_opt(&mut meta, "default_tls_container_ref", jstr(data, "default_tls_container_ref"));
            insert_opt(&mut meta, "sni_container_refs", join_values(data, "sni_container_refs"));
            insert_opt(&mut meta, "security_policy_id", jstr(data, "security_policy_id"));
            match (jstr(data, "protocol"), jstr(data, "protocol_port")) {
                (Some(p), Some(port)) => Some(format!("{p}:{port}")),
                _ => jstr(data, "protocol"),
            }
        }
        "certificate" => {
            insert_opt(&mut meta, "domain", jstr(data, "domain"));
            insert_opt(&mut meta, "brand", jstr(data, "brand"));
            insert_opt(&mut meta, "type", jstr(data, "type"));
            insert_opt(&mut meta, "expire_time", jstr(data, "expire_time"));
            insert_opt(&mut meta, "validity_period", jstr(data, "validity_period"));
            jstr(data, "domain")
        }
        "rds" => {
            let engine = data
                .pointer("/datastore/type")
                .and_then(jvalue_to_string)
                .or_else(|| jstr(data, "datastore_type"));
            let version = data.pointer("/datastore/version").and_then(jvalue_to_string);
            insert_opt(&mut meta, "engine", engine.clone());
            insert_opt(&mut meta, "engine_version", version.clone());
            insert_opt(&mut meta, "type", jstr(data, "type"));
            insert_opt(&mut meta, "port", jstr(data, "port"));
            insert_opt(&mut meta, "private_ips", join_values(data, "private_ips"));
            insert_opt(&mut meta, "public_ips", join_values(data, "public_ips"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "subnet_id", jstr(data, "subnet_id"));
            insert_opt(&mut meta, "security_group_id", jstr(data, "security_group_id"));
            insert_opt(&mut meta, "flavor_ref", jstr(data, "flavor_ref"));
            insert_opt(&mut meta, "cpu", jstr(data, "cpu"));
            insert_opt(&mut meta, "mem", jstr(data, "mem"));
            insert_opt(&mut meta, "volume_size", jstr(data, "volume"));
            match (engine, version) {
                (Some(e), Some(v)) => Some(format!("{e} {v}")),
                (Some(e), None) => Some(e),
                _ => join_values(data, "private_ips"),
            }
        }
        "dcs" => {
            insert_opt(&mut meta, "engine", jstr(data, "engine"));
            insert_opt(&mut meta, "engine_version", jstr(data, "engine_version"));
            insert_opt(&mut meta, "capacity", jstr(data, "capacity").map(|v| format!("{v} GB")));
            insert_opt(&mut meta, "ip", jstr(data, "ip").or_else(|| jstr(data, "domain_name")));
            insert_opt(&mut meta, "port", jstr(data, "port"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "subnet_id", jstr(data, "subnet_id"));
            insert_opt(&mut meta, "security_group_id", jstr(data, "security_group_id"));
            insert_opt(&mut meta, "node_count", jstr(data, "node_count"));
            insert_opt(&mut meta, "used_memory", jstr(data, "used_memory"));
            insert_opt(&mut meta, "max_memory", jstr(data, "max_memory"));
            jstr(data, "ip").or_else(|| jstr(data, "domain_name"))
        }
        "dcs_node" => {
            insert_opt(&mut meta, "instance_id", jstr(data, "instance_id"));
            insert_opt(&mut meta, "node_role", jstr(data, "node_role"));
            insert_opt(&mut meta, "node_type", jstr(data, "node_type"));
            insert_opt(&mut meta, "node_ip", jstr(data, "node_ip"));
            insert_opt(&mut meta, "node_port", jstr(data, "node_port"));
            insert_opt(&mut meta, "az_code", jstr(data, "az_code"));
            match (jstr(data, "node_ip"), jstr(data, "node_port")) {
                (Some(ip), Some(port)) => Some(format!("{ip}:{port}")),
                _ => jstr(data, "node_type"),
            }
        }
        "rocketmq" => {
            insert_opt(&mut meta, "engine", jstr(data, "engine"));
            insert_opt(&mut meta, "engine_version", jstr(data, "engine_version"));
            insert_opt(&mut meta, "specification", jstr(data, "specification"));
            insert_opt(&mut meta, "type", jstr(data, "type"));
            insert_opt(&mut meta, "vpc_id", jstr(data, "vpc_id"));
            insert_opt(&mut meta, "subnet_id", jstr(data, "subnet_id"));
            insert_opt(&mut meta, "security_group_id", jstr(data, "security_group_id"));
            insert_opt(&mut meta, "storage_space", jstr(data, "storage_space"));
            insert_opt(&mut meta, "broker_num", jstr(data, "broker_num"));
            jstr(data, "specification").or_else(|| jstr(data, "engine_version"))
        }
        "smn_topic" => {
            insert_opt(&mut meta, "topic_urn", jstr(data, "topic_urn"));
            insert_opt(&mut meta, "topic_id", jstr(data, "topic_id"));
            insert_opt(&mut meta, "display_name", jstr(data, "display_name"));
            insert_opt(&mut meta, "create_time", jstr(data, "create_time"));
            jstr(data, "display_name").or_else(|| jstr(data, "topic_urn"))
        }
        "obs_bucket" => {
            insert_opt(&mut meta, "location", jstr(data, "location"));
            insert_opt(&mut meta, "creation_date", jstr(data, "creation_date"));
            insert_opt(&mut meta, "bucket_type", jstr(data, "bucket_type"));
            jstr(data, "location")
        }
        "kms_key" => {
            insert_opt(&mut meta, "key_alias", jstr(data, "key_alias"));
            insert_opt(&mut meta, "key_spec", jstr(data, "key_spec"));
            insert_opt(&mut meta, "key_usage", jstr(data, "key_usage"));
            insert_opt(&mut meta, "key_state", jstr(data, "key_state"));
            insert_opt(&mut meta, "creation_date", jstr(data, "creation_date"));
            insert_opt(&mut meta, "expiration_time", jstr(data, "expiration_time"));
            jstr(data, "key_spec")
        }
        "keypair" => {
            insert_opt(&mut meta, "fingerprint", jstr(data, "fingerprint"));
            insert_opt(&mut meta, "type", jstr(data, "type"));
            insert_opt(&mut meta, "scope", jstr(data, "scope"));
            jstr(data, "fingerprint")
        }
        _ => None,
    };
    (sublabel, meta)
}

/// Pure topology graph builder. Cloud accounts are NOT graph nodes; instead
/// every cloud node carries `account_id` / `account_name` in its metadata so
/// the UI can filter all cloud resources by account.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_topology_graph(
    accounts: &[CloudAccount],
    cloud_instances: &[CloudInstance],
    cloud_resources: &[CloudResource],
    hosts: &[Host],
    registries: &[RegistrySource],
    service_instances: &[ServiceInstance],
) -> TopologyGraph {
    let mut nodes: Vec<TopologyNode> = Vec::new();
    let mut edges: Vec<TopologyEdge> = Vec::new();
    let mut node_ids: BTreeSet<String> = BTreeSet::new();

    let mut push_node = |n: TopologyNode| {
        if node_ids.insert(n.id.clone()) {
            nodes.push(n);
        }
    };

    let account_name: BTreeMap<&str, &str> = accounts
        .iter()
        .map(|a| (a.id.as_str(), a.name.as_str()))
        .collect();

    let host_ids: BTreeSet<String> = hosts.iter().map(|h| h.id.clone()).collect();
    for host in hosts {
        let mut meta = BTreeMap::new();
        meta.insert("address".into(), host.address.clone());
        meta.insert("port".into(), host.port.to_string());
        meta.insert("username".into(), host.username.clone());
        if !host.tags.is_empty() {
            meta.insert("tags".into(), host.tags.join(","));
        }
        push_node(node(
            format!("host:{}", host.id),
            "host",
            host.name.clone(),
            Some(format!("{}@{}:{}", host.username, host.address, host.port)),
            meta,
        ));
    }

    // Indexes for relationship matching.
    let mut instance_idx: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut ip_idx: BTreeMap<(String, String), String> = BTreeMap::new();
    for instance in cloud_instances {
        let instance_node_id =
            format!("cloud_instance:{}:{}", instance.account_id, instance.instance_id);
        let mut meta = BTreeMap::new();
        meta.insert("provider".into(), instance.provider.clone());
        meta.insert("account_id".into(), instance.account_id.clone());
        insert_opt(
            &mut meta,
            "account_name",
            account_name
                .get(instance.account_id.as_str())
                .map(|s| (*s).to_string()),
        );
        meta.insert("region".into(), instance.region.clone());
        meta.insert("status".into(), instance.status.clone());
        insert_opt(&mut meta, "zone", instance.zone.clone());
        insert_opt(&mut meta, "instance_type", instance.instance_type.clone());
        insert_opt(&mut meta, "public_ip", instance.public_ip.clone());
        insert_opt(&mut meta, "private_ip", instance.private_ip.clone());
        insert_opt(&mut meta, "os_name", instance.os_name.clone());
        if !instance.tags.is_empty() {
            let tags = instance
                .tags
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(",");
            meta.insert("tags".into(), tags);
        }
        push_node(node(
            instance_node_id.clone(),
            "cloud_instance",
            instance.name.clone(),
            Some(instance.instance_id.clone()),
            meta,
        ));
        instance_idx.insert(
            (instance.account_id.clone(), instance.instance_id.clone()),
            instance_node_id.clone(),
        );
        if let Some(ip) = &instance.public_ip {
            ip_idx.insert((instance.account_id.clone(), ip.clone()), instance_node_id.clone());
        }
        if let Some(ip) = &instance.private_ip {
            ip_idx.insert((instance.account_id.clone(), ip.clone()), instance_node_id.clone());
        }
        if let Some((host, reason)) = link_instance_to_host(instance, hosts) {
            if host_ids.contains(&host.id) {
                edges.push(edge(
                    &instance_node_id,
                    &format!("host:{}", host.id),
                    "hosted_on",
                    Some(reason.to_string()),
                ));
            }
        }
    }

    // Cloud product resources (EVS, network, security, ELB, databases, ...).
    let mut resource_idx: BTreeMap<(String, String, String), String> = BTreeMap::new();
    let mut elb_port_idx: BTreeMap<(String, String), String> = BTreeMap::new();
    for resource in cloud_resources {
        let node_id = resource_node_id(resource);
        let (sublabel, extra_meta) = resource_node_label(resource);
        let mut meta = BTreeMap::new();
        meta.insert("provider".into(), resource.provider.clone());
        meta.insert("account_id".into(), resource.account_id.clone());
        insert_opt(
            &mut meta,
            "account_name",
            account_name
                .get(resource.account_id.as_str())
                .map(|s| (*s).to_string()),
        );
        meta.insert("region".into(), resource.region.clone());
        meta.insert("resource_type".into(), resource.resource_type.clone());
        insert_opt(&mut meta, "status", resource.status.clone());
        for (k, v) in extra_meta {
            meta.insert(k, v);
        }
        push_node(node(
            node_id.clone(),
            &resource_kind(&resource.resource_type),
            resource.name.clone(),
            sublabel,
            meta,
        ));
        resource_idx.insert(
            (
                resource.account_id.clone(),
                resource.resource_type.clone(),
                resource.resource_id.clone(),
            ),
            node_id.clone(),
        );
        if resource.resource_type == "elb" {
            if let Some(port_id) = jstr(&resource.data, "vip_port_id") {
                elb_port_idx.insert((resource.account_id.clone(), port_id), node_id);
            }
        }
    }

    let find_res = |account: &str, rtype: &str, rid: &str| -> Option<String> {
        resource_idx
            .get(&(account.to_string(), rtype.to_string(), rid.to_string()))
            .cloned()
    };

    for resource in cloud_resources {
        let src = resource_node_id(resource);
        let acc = resource.account_id.as_str();
        match resource.resource_type.as_str() {
            "evs" => {
                for att in jarr(&resource.data, "attachments") {
                    if let Some(server_id) = jstr(att, "server_id") {
                        if let Some(inst) = instance_idx.get(&(acc.to_string(), server_id)) {
                            edges.push(edge(
                                &src,
                                inst,
                                "attached_to",
                                jstr(att, "device"),
                            ));
                        }
                    }
                }
                if let Some(cmkid) = resource
                    .data
                    .pointer("/metadata/__system__cmkid")
                    .and_then(jvalue_to_string)
                    .or_else(|| jstr(&resource.data, "cmkid"))
                {
                    if let Some(kms) = find_res(acc, "kms_key", &cmkid) {
                        edges.push(edge(&src, &kms, "encrypted_by", None));
                    }
                }
            }
            "eip" => {
                if let Some(port_id) = jstr(&resource.data, "port_id") {
                    if let Some(elb) = elb_port_idx.get(&(acc.to_string(), port_id)) {
                        edges.push(edge(&src, elb, "bound_to", Some("vip_port_id".into())));
                    }
                }
                if let Some(private_ip) = jstr(&resource.data, "private_ip_address") {
                    if let Some(inst) = ip_idx.get(&(acc.to_string(), private_ip)) {
                        edges.push(edge(&src, inst, "bound_to", Some("private_ip".into())));
                    }
                }
                if let Some(bw_id) = jstr(&resource.data, "bandwidth_id") {
                    if let Some(bw) = find_res(acc, "bandwidth", &bw_id) {
                        edges.push(edge(&src, &bw, "uses_bandwidth", None));
                    }
                }
            }
            "subnet" => {
                if let Some(vpc_id) = jstr(&resource.data, "vpc_id") {
                    if let Some(vpc) = find_res(acc, "vpc", &vpc_id) {
                        edges.push(edge(&src, &vpc, "in_vpc", None));
                    }
                }
            }
            "hss_host" => {
                let mut target = jstr(&resource.data, "resource_id")
                    .and_then(|id| instance_idx.get(&(acc.to_string(), id)).cloned());
                let mut reason = "resource_id";
                if target.is_none() {
                    target = jstr(&resource.data, "host_id")
                        .and_then(|id| instance_idx.get(&(acc.to_string(), id)).cloned());
                    reason = "host_id";
                }
                if target.is_none() {
                    if let Some(ip) = jstr(&resource.data, "private_ip")
                        .or_else(|| jstr(&resource.data, "public_ip"))
                    {
                        target = ip_idx.get(&(acc.to_string(), ip)).cloned();
                        reason = "ip";
                    }
                }
                if let Some(inst) = target {
                    edges.push(edge(&src, &inst, "protects", Some(reason.into())));
                }
            }
            "elb" => {
                if let Some(vpc_id) = jstr(&resource.data, "vpc_id") {
                    if let Some(vpc) = find_res(acc, "vpc", &vpc_id) {
                        edges.push(edge(&src, &vpc, "in_vpc", None));
                    }
                }
                if let Some(subnet_id) = jstr(&resource.data, "vip_subnet_cidr_id")
                    .or_else(|| jstr(&resource.data, "vip_subnet_id"))
                {
                    if let Some(subnet) = find_res(acc, "subnet", &subnet_id) {
                        edges.push(edge(&src, &subnet, "in_subnet", None));
                    }
                }
                for key in ["publicips", "eips"] {
                    for item in jarr(&resource.data, key) {
                        if let Some(eip_id) = id_of(item) {
                            if let Some(eip) = find_res(acc, "eip", &eip_id) {
                                edges.push(edge(&eip, &src, "bound_to", Some("eip".into())));
                            }
                        }
                    }
                }
            }
            "listener" => {
                let mut lb_ids: Vec<String> = jarr(&resource.data, "loadbalancers")
                    .iter()
                    .filter_map(|v| id_of(v))
                    .collect();
                if let Some(lb_id) = jstr(&resource.data, "loadbalancer_id") {
                    lb_ids.push(lb_id);
                }
                for lb_id in lb_ids {
                    if let Some(elb) = find_res(acc, "elb", &lb_id) {
                        edges.push(edge(&elb, &src, "has_listener", None));
                    }
                }
                let mut cert_refs: Vec<String> = Vec::new();
                if let Some(c) = jstr(&resource.data, "default_tls_container_ref") {
                    cert_refs.push(c);
                }
                if let Some(c) = jstr(&resource.data, "client_ca_tls_container_ref") {
                    cert_refs.push(c);
                }
                for item in jarr(&resource.data, "sni_container_refs") {
                    if let Some(c) = jvalue_to_string(item) {
                        cert_refs.push(c);
                    }
                }
                for cert_ref in cert_refs {
                    let candidate = cert_ref.rsplit(':').next().unwrap_or(&cert_ref).to_string();
                    let cert_node = find_res(acc, "certificate", &cert_ref)
                        .or_else(|| find_res(acc, "certificate", &candidate));
                    if let Some(cert) = cert_node {
                        edges.push(edge(&src, &cert, "uses_cert", None));
                    }
                }
            }
            "rds" | "dcs" | "rocketmq" => {
                if let Some(vpc_id) = jstr(&resource.data, "vpc_id") {
                    if let Some(vpc) = find_res(acc, "vpc", &vpc_id) {
                        edges.push(edge(&src, &vpc, "in_vpc", None));
                    }
                }
                if let Some(subnet_id) = jstr(&resource.data, "subnet_id") {
                    if let Some(subnet) = find_res(acc, "subnet", &subnet_id) {
                        edges.push(edge(&src, &subnet, "in_subnet", None));
                    }
                }
                if let Some(sg_ids) = jstr(&resource.data, "security_group_id") {
                    for sg_id in sg_ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        if let Some(sg) = find_res(acc, "security_group", sg_id) {
                            edges.push(edge(&src, &sg, "uses_security_group", None));
                        }
                    }
                }
            }
            "dcs_node" => {
                if let Some(iid) = jstr(&resource.data, "instance_id") {
                    if let Some(dcs) = find_res(acc, "dcs", &iid) {
                        edges.push(edge(&src, &dcs, "node_of", None));
                    }
                }
            }
            _ => {}
        }
    }

    let registry_name: BTreeMap<&str, &str> = registries
        .iter()
        .map(|r| (r.id.as_str(), r.name.as_str()))
        .collect();
    for registry in registries {
        let mut meta = BTreeMap::new();
        meta.insert("provider".into(), registry.provider.clone());
        meta.insert("server_url".into(), registry.server_url.clone());
        meta.insert(
            "namespace".into(),
            if registry.namespace.is_empty() {
                "public".to_string()
            } else {
                registry.namespace.clone()
            },
        );
        meta.insert("group".into(), registry.group.clone());
        insert_opt(&mut meta, "username", registry.username.clone());
        push_node(node(
            format!("registry:{}", registry.id),
            "registry",
            registry.name.clone(),
            Some(registry.provider.clone()),
            meta,
        ));
    }

    // group service instances by (registry, namespace, group, service)
    let mut services: BTreeMap<(String, String, String, String), (usize, usize)> = BTreeMap::new();
    for inst in service_instances {
        let entry = services
            .entry((
                inst.registry_id.clone(),
                inst.namespace.clone(),
                inst.group.clone(),
                inst.service.clone(),
            ))
            .or_insert((0, 0));
        entry.0 += 1;
        if inst.healthy {
            entry.1 += 1;
        }
    }
    for ((registry_id, namespace, group, service), (total, healthy)) in &services {
        let service_node_id = format!("service:{registry_id}:{group}:{service}");
        let mut meta = BTreeMap::new();
        meta.insert("registry_id".into(), registry_id.clone());
        insert_opt(
            &mut meta,
            "registry_name",
            registry_name.get(registry_id.as_str()).map(|s| (*s).to_string()),
        );
        meta.insert("namespace".into(), namespace.clone());
        meta.insert("group".into(), group.clone());
        meta.insert("instance_count".into(), total.to_string());
        meta.insert("healthy_count".into(), healthy.to_string());
        push_node(node(
            service_node_id.clone(),
            "service",
            service.clone(),
            Some(group.clone()),
            meta,
        ));
        if registry_name.contains_key(registry_id.as_str()) {
            edges.push(edge(
                &service_node_id,
                &format!("registry:{registry_id}"),
                "registered_in",
                None,
            ));
        }
    }

    for inst in service_instances {
        let service_node_id = format!(
            "service:{}:{}:{}",
            inst.registry_id, inst.group, inst.service
        );
        let instance_node_id = format!(
            "service_instance:{}:{}:{}:{}:{}",
            inst.registry_id, inst.group, inst.service, inst.ip, inst.port
        );
        let mut meta = BTreeMap::new();
        meta.insert("healthy".into(), inst.healthy.to_string());
        meta.insert("enabled".into(), inst.enabled.to_string());
        meta.insert("cluster".into(), inst.cluster.clone());
        meta.insert("namespace".into(), inst.namespace.clone());
        meta.insert("group".into(), inst.group.clone());
        meta.insert("service".into(), inst.service.clone());
        if let Some(weight) = inst.weight {
            meta.insert("weight".into(), weight.to_string());
        }
        if !inst.metadata.is_empty() {
            let metadata = inst
                .metadata
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(",");
            meta.insert("metadata".into(), metadata);
        }
        push_node(node(
            instance_node_id.clone(),
            "service_instance",
            format!("{}:{}", inst.ip, inst.port),
            Some(inst.service.clone()),
            meta,
        ));
        edges.push(edge(&instance_node_id, &service_node_id, "instance_of", None));
        if let Some((host, reason)) = crate::registry::link_service_instance_to_host(inst, hosts) {
            if host_ids.contains(&host.id) {
                edges.push(edge(
                    &instance_node_id,
                    &format!("host:{}", host.id),
                    "runs_on",
                    Some(reason.to_string()),
                ));
            }
        }
    }

    let mut seen_edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    edges.retain(|e| {
        seen_edges.insert((e.source.clone(), e.target.clone(), e.kind.clone()))
    });

    TopologyGraph {
        nodes,
        edges,
        generated_at: Utc::now(),
    }
}

impl App {
    /// Build the unified architecture graph (cloud resources + hosts + registry services).
    pub async fn get_architecture_graph(&self) -> Result<TopologyGraph, AppError> {
        let accounts = self.cloud_store.list_accounts().await?;
        let cloud_instances = self.cloud_store.list_instances(None).await?;
        let cloud_resources = self.cloud_store.list_resources(None).await?;
        let hosts = self.hosts.list().await?;
        let registries = self.registry_store.list_sources().await?;
        let service_instances = self.registry_store.list_instances(None).await?;
        Ok(build_topology_graph(
            &accounts,
            &cloud_instances,
            &cloud_resources,
            &hosts,
            &registries,
            &service_instances,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::AuthMethod;

    fn host(id: &str, name: &str, address: &str) -> Host {
        let now = Utc::now();
        Host {
            id: id.into(),
            name: name.into(),
            address: address.into(),
            port: 22,
            username: "root".into(),
            auth: AuthMethod::Password { secret_ref: "x".into() },
            tags: vec![],
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn builds_expected_topology_without_account_nodes() {
        let now = Utc::now();
        let accounts = vec![CloudAccount {
            id: "acc-1".into(),
            name: "ali-prod".into(),
            provider: "aliyun".into(),
            access_key_id: "AK".into(),
            regions: vec!["cn-hangzhou".into()],
            created_at: now,
            updated_at: now,
        }];
        let cloud_instances = vec![CloudInstance {
            provider: "aliyun".into(),
            account_id: "acc-1".into(),
            instance_id: "i-1".into(),
            name: "web-1".into(),
            region: "cn-hangzhou".into(),
            zone: Some("cn-hangzhou-h".into()),
            instance_type: Some("ecs.t6".into()),
            status: "Running".into(),
            public_ip: Some("47.1.2.3".into()),
            private_ip: Some("10.0.0.5".into()),
            os_name: None,
            tags: BTreeMap::new(),
            fetched_at: now,
        }];
        let hosts = vec![host("h1", "web-host", "10.0.0.5"), host("h2", "db-host", "10.0.0.9")];
        let registries = vec![RegistrySource {
            id: "reg-1".into(),
            name: "nacos-dev".into(),
            provider: "nacos".into(),
            server_url: "http://127.0.0.1:8848".into(),
            namespace: "dev".into(),
            group: "DEFAULT_GROUP".into(),
            username: None,
            created_at: now,
            updated_at: now,
        }];
        let service_instances = vec![
            ServiceInstance {
                registry_id: "reg-1".into(),
                namespace: "dev".into(),
                group: "DEFAULT_GROUP".into(),
                service: "order-service".into(),
                ip: "10.0.0.5".into(),
                port: 8080,
                healthy: true,
                enabled: true,
                weight: Some(1.0),
                cluster: "DEFAULT".into(),
                metadata: BTreeMap::new(),
                fetched_at: now,
            },
            ServiceInstance {
                registry_id: "reg-1".into(),
                namespace: "dev".into(),
                group: "DEFAULT_GROUP".into(),
                service: "order-service".into(),
                ip: "10.0.0.9".into(),
                port: 8080,
                healthy: false,
                enabled: true,
                weight: None,
                cluster: "DEFAULT".into(),
                metadata: BTreeMap::new(),
                fetched_at: now,
            },
        ];
        let graph = build_topology_graph(
            &accounts,
            &cloud_instances,
            &[],
            &hosts,
            &registries,
            &service_instances,
        );

        let count_kind = |kind: &str| graph.nodes.iter().filter(|n| n.kind == kind).count();
        // cloud_account is no longer a node
        assert_eq!(count_kind("cloud_account"), 0);
        assert_eq!(count_kind("cloud_instance"), 1);
        assert_eq!(count_kind("host"), 2);
        assert_eq!(count_kind("registry"), 1);
        assert_eq!(count_kind("service"), 1);
        assert_eq!(count_kind("service_instance"), 2);
        assert_eq!(graph.nodes.len(), 7);

        let edge = |kind: &str| graph.edges.iter().filter(|e| e.kind == kind).count();
        assert_eq!(edge("belongs_to"), 0);
        assert_eq!(edge("hosted_on"), 1);
        assert_eq!(edge("registered_in"), 1);
        assert_eq!(edge("instance_of"), 2);
        assert_eq!(edge("runs_on"), 2);
        assert_eq!(graph.edges.len(), 6);

        let hosted = graph.edges.iter().find(|e| e.kind == "hosted_on").unwrap();
        assert_eq!(hosted.target, "host:h1");
        assert_eq!(hosted.label.as_deref(), Some("private_ip"));
        let instance = graph.nodes.iter().find(|n| n.kind == "cloud_instance").unwrap();
        assert_eq!(instance.meta.get("account_id").map(String::as_str), Some("acc-1"));
        assert_eq!(instance.meta.get("account_name").map(String::as_str), Some("ali-prod"));
    }

    #[test]
    fn builds_product_resource_nodes_and_edges() {
        let now = Utc::now();
        let accounts = vec![CloudAccount {
            id: "acc-1".into(),
            name: "huawei-main".into(),
            provider: "huawei".into(),
            access_key_id: "AK".into(),
            regions: vec!["cn-north-4".into()],
            created_at: now,
            updated_at: now,
        }];
        let instances = vec![CloudInstance {
            provider: "huawei".into(),
            account_id: "acc-1".into(),
            instance_id: "ecs-1".into(),
            name: "prod-1".into(),
            region: "cn-north-4".into(),
            zone: None,
            instance_type: None,
            status: "ACTIVE".into(),
            public_ip: Some("1.2.3.4".into()),
            private_ip: Some("10.0.0.10".into()),
            os_name: None,
            tags: BTreeMap::new(),
            fetched_at: now,
        }];
        let mk = |rtype: &str, id: &str, data: Value| CloudResource {
            provider: "huawei".into(),
            account_id: "acc-1".into(),
            resource_type: rtype.into(),
            resource_id: id.into(),
            name: format!("{rtype}-{id}"),
            region: "cn-north-4".into(),
            status: Some("ACTIVE".into()),
            data,
            fetched_at: now,
        };
        let resources = vec![
            mk(
                "evs",
                "disk-1",
                serde_json::json!({
                    "attachments": [{"server_id": "ecs-1", "device": "/dev/vda"}],
                    "metadata": {"__system__cmkid": "key-1"},
                    "size": 40,
                    "volume_type": "SSD"
                }),
            ),
            mk("kms_key", "key-1", serde_json::json!({"key_alias": "alias-1", "key_spec": "AES_256"})),
            mk(
                "eip",
                "eip-1",
                serde_json::json!({"public_ip_address": "1.2.3.4", "port_id": "vip-port-1", "bandwidth_id": "bw-1"}),
            ),
            mk("bandwidth", "bw-1", serde_json::json!({"size": 100})),
            mk(
                "elb",
                "lb-1",
                serde_json::json!({"vip_port_id": "vip-port-1", "vpc_id": "vpc-1", "vip_subnet_cidr_id": "sub-1", "vip_address": "1.2.3.4"}),
            ),
            mk(
                "listener",
                "ls-1",
                serde_json::json!({"protocol": "HTTPS", "protocol_port": 443, "loadbalancers": [{"id": "lb-1"}], "default_tls_container_ref": "cert-1"}),
            ),
            mk("certificate", "cert-1", serde_json::json!({"domain": "example.com"})),
            mk("security_group", "sg-1", serde_json::json!({"name": "sg-1"})),
            mk("vpc", "vpc-1", serde_json::json!({"cidr": "192.168.0.0/16"})),
            mk("subnet", "sub-1", serde_json::json!({"cidr": "192.168.1.0/24", "vpc_id": "vpc-1"})),
            mk("dcs", "dcs-1", serde_json::json!({"engine": "Redis", "vpc_id": "vpc-1", "subnet_id": "sub-1", "security_group_id": "sg-1"})),
            mk("dcs_node", "dcs-1:n1", serde_json::json!({"instance_id": "dcs-1", "node_ip": "10.0.0.20", "node_port": "6379"})),
            mk("rds", "rds-1", serde_json::json!({"datastore": {"type": "MySQL", "version": "8.0"}, "vpc_id": "vpc-1", "subnet_id": "sub-1", "security_group_id": "sg-1"})),
            mk("hss_host", "hss-1", serde_json::json!({"resource_id": "ecs-1", "agent_status": "online", "private_ip": "10.0.0.10"})),
            mk("smn_topic", "topic-1", serde_json::json!({"topic_urn": "urn:smn:cn-north-4:acc:topic-1"})),
        ];
        let graph = build_topology_graph(&accounts, &instances, &resources, &[], &[], &[]);
        let count_kind = |kind: &str| graph.nodes.iter().filter(|n| n.kind == kind).count();
        assert_eq!(count_kind("cloud_account"), 0);
        assert_eq!(count_kind("cloud_instance"), 1);
        assert_eq!(count_kind("cloud_evs"), 1);
        assert_eq!(count_kind("cloud_eip"), 1);
        assert_eq!(count_kind("cloud_elb"), 1);
        assert_eq!(count_kind("cloud_listener"), 1);
        assert_eq!(count_kind("cloud_certificate"), 1);
        assert_eq!(count_kind("cloud_dcs"), 1);
        assert_eq!(count_kind("cloud_dcs_node"), 1);
        assert_eq!(count_kind("cloud_rds"), 1);
        assert_eq!(count_kind("cloud_hss_host"), 1);

        let has_edge = |kind: &str| graph.edges.iter().any(|e| e.kind == kind);
        assert!(has_edge("attached_to"));
        assert!(has_edge("encrypted_by"));
        assert!(has_edge("bound_to"));
        assert!(has_edge("uses_bandwidth"));
        assert!(has_edge("has_listener"));
        assert!(has_edge("uses_cert"));
        assert!(has_edge("node_of"));
        assert!(has_edge("protects"));
        assert!(has_edge("in_vpc"));
        assert!(has_edge("in_subnet"));
        assert!(has_edge("uses_security_group"));
        let eip = graph.nodes.iter().find(|n| n.kind == "cloud_eip").unwrap();
        assert_eq!(eip.meta.get("account_id").map(String::as_str), Some("acc-1"));
        assert_eq!(eip.meta.get("account_name").map(String::as_str), Some("huawei-main"));
    }
}

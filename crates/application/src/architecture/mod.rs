use std::collections::BTreeMap;

use domain::{Host, TopologyGraph};
use crate::{App, AppError};

mod config_edges;
mod graph;
mod runtime;
mod snapshot;

use config_edges::{attach_config_reference_edges, resolve_config_hostnames};
use graph::build_topology_graph;

impl App {
    /// Latest runtime snapshot collected by the background scheduler, if any.
    pub fn cached_architecture_runtime(&self) -> Option<domain::ArchitectureRuntime> {
        self.architecture_runtime_cache
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Build the unified architecture graph (cloud resources + hosts + registry services).
    pub async fn get_architecture_graph(&self) -> Result<TopologyGraph, AppError> {
        let accounts = self.cloud_store.list_accounts().await?;
        let cloud_instances = self.cloud_store.list_instances(None).await?;
        let cloud_resources = self.cloud_store.list_resources(None).await?;
        // Cloud-managed hosts without credentials are workbench-only placeholders;
        // keep the architecture view focused on usable hosts.
        let hosts: Vec<Host> = self
            .hosts
            .list()
            .await?
            .into_iter()
            .filter(|host| host.has_credentials())
            .collect();
        let registries = self.registry_store.list_sources().await?;
        let service_instances = self.registry_store.list_instances(None).await?;
        let configs = self
            .registry_store
            .list_configs(None, None)
            .await
            .unwrap_or_default();
        let mut config_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for config in &configs {
            *config_counts.entry(config.registry_id.as_str()).or_insert(0) += 1;
        }
        let mut graph = build_topology_graph(
            &accounts,
            &cloud_instances,
            &cloud_resources,
            &hosts,
            &registries,
            &service_instances,
        );
        for node in &mut graph.nodes {
            if node.kind == "registry" {
                let id = node.id.strip_prefix("registry:").unwrap_or("");
                node.meta.insert(
                    "config_count".into(),
                    config_counts.get(id).copied().unwrap_or(0).to_string(),
                );
            }
        }
        let resolved_hosts = resolve_config_hostnames(&configs).await;
        attach_config_reference_edges(
            &mut graph,
            &cloud_instances,
            &cloud_resources,
            &hosts,
            &service_instances,
            &configs,
            &resolved_hosts,
        );
        Ok(graph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::runtime::*;
    use chrono::Utc;
    use domain::{
        AuthMethod, CloudAccount, CloudInstance, CloudResource, RegistryConfig, RegistrySource,
        ServiceInstance, TopologyEdge,
    };
    use serde_json::Value;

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
            managed_by: None,
            cloud_account_id: None,
            cloud_provider: None,
            cloud_instance_id: None,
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
        // two service instances -> hosts + one matched IP -> cloud instance
        assert_eq!(edge("runs_on"), 3);
        assert_eq!(graph.edges.len(), 7);
        let service_hosting = graph
            .edges
            .iter()
            .find(|e| e.kind == "runs_on" && e.target == "cloud_instance:acc-1:i-1")
            .unwrap();
        assert_eq!(service_hosting.label.as_deref(), Some("private_ip"));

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
                serde_json::json!({
                    "vip_port_id": "vip-port-1",
                    "vpc_id": "vpc-1",
                    "vip_subnet_cidr_id": "sub-1",
                    "vip_address": "1.2.3.4",
                    "pools": [{
                        "id": "pool-1",
                        "protocol": "HTTP",
                        "listener_ids": ["ls-1"],
                        "members": [{"address": "10.0.0.10", "protocol_port": 443}]
                    }]
                }),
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
        assert!(has_edge("forwards_to"));
        assert!(has_edge("node_of"));
        assert!(has_edge("protects"));
        assert!(has_edge("in_vpc"));
        assert!(has_edge("in_subnet"));
        assert!(has_edge("uses_security_group"));
        let eip = graph.nodes.iter().find(|n| n.kind == "cloud_eip").unwrap();
        assert_eq!(eip.meta.get("account_id").map(String::as_str), Some("acc-1"));
        assert_eq!(eip.meta.get("account_name").map(String::as_str), Some("huawei-main"));
    }

    #[test]
    fn maps_live_tool_endpoints_for_traffic() {
        let now = Utc::now();
        let mk = |rtype: &str, rid: &str, data: Value| CloudResource {
            provider: "huawei".into(),
            account_id: "acc".into(),
            resource_type: rtype.into(),
            resource_id: rid.into(),
            name: format!("{rtype}-{rid}"),
            region: "cn-north-4".into(),
            status: Some("ACTIVE".into()),
            data,
            fetched_at: now,
        };
        let resources = vec![
            mk(
                "rds",
                "db-1",
                serde_json::json!({
                    "name": "db-1",
                    "port": 3306,
                    "private_ips": ["10.0.0.9"],
                    "datastore": {"type": "MySQL"}
                }),
            ),
            mk(
                "dcs",
                "dcs-1",
                serde_json::json!({
                    "name": "dcs-1",
                    "instance_id": "dcs-1",
                    "ip": "10.0.0.20",
                    "port": 6379
                }),
            ),
            mk(
                "dcs_node",
                "node-1",
                serde_json::json!({
                    "instance_id": "dcs-1",
                    "node_ip": "10.0.0.21",
                    "node_port": 6379
                }),
            ),
            mk(
                "rocketmq",
                "mq-1",
                serde_json::json!({
                    "name": "mq-1",
                    "cross_vpc_info": "{\"10.0.0.30\":{\"advertised_ip\":\"10.0.0.30\",\"broker_port\":\"10100\"}}"
                }),
            ),
            mk("elb", "lb-1", serde_json::json!({"vip_address": "10.0.0.40"})),
            mk(
                "listener",
                "ls-1",
                serde_json::json!({
                    "protocol_port": 443,
                    "loadbalancers": [{"id": "lb-1"}]
                }),
            ),
        ];
        let index = build_tool_index(&resources);
        assert_eq!(
            index.lookup("10.0.0.9", 3306).unwrap().node_id,
            "cloud_rds:acc:db-1"
        );
        assert_eq!(
            index.lookup("10.0.0.20", 6379).unwrap().node_id,
            "cloud_dcs:acc:dcs-1"
        );
        assert_eq!(
            index.lookup("10.0.0.21", 6379).unwrap().node_id,
            "cloud_dcs:acc:dcs-1"
        );
        assert_eq!(
            index.lookup("10.0.0.30", 10100).unwrap().node_id,
            "cloud_rocketmq:acc:mq-1"
        );
        assert_eq!(
            index.lookup("10.0.0.40", 443).unwrap().node_id,
            "cloud_elb:acc:lb-1"
        );
        assert!(index.lookup("10.9.9.9", 9999).is_none());
    }

    #[test]
    fn splits_endpoints() {
        assert_eq!(
            split_host_port("10.0.0.5:8080"),
            Some(("10.0.0.5".to_string(), 8080))
        );
        assert_eq!(
            split_host_port("[::1]:22"),
            Some(("::1".to_string(), 22))
        );
        assert_eq!(split_host_port("not-an-endpoint"), None);
    }

    #[test]
    fn derives_config_reference_edges() {
        let now = Utc::now();
        let accounts = vec![CloudAccount {
            id: "acc".into(),
            name: "hw".into(),
            provider: "huawei".into(),
            access_key_id: "AK".into(),
            regions: vec!["cn-north-4".into()],
            created_at: now,
            updated_at: now,
        }];
        let instances = vec![CloudInstance {
            provider: "huawei".into(),
            account_id: "acc".into(),
            instance_id: "ecs-1".into(),
            name: "prod-01".into(),
            region: "cn-north-4".into(),
            zone: None,
            instance_type: None,
            status: "ACTIVE".into(),
            public_ip: None,
            private_ip: Some("10.0.0.10".into()),
            os_name: None,
            tags: BTreeMap::new(),
            fetched_at: now,
        }];
        let resources = vec![
            CloudResource {
                provider: "huawei".into(),
                account_id: "acc".into(),
                resource_type: "dcs".into(),
                resource_id: "dcs-1".into(),
                name: "redis-1".into(),
                region: "cn-north-4".into(),
                status: Some("RUNNING".into()),
                data: serde_json::json!({
                    "instance_id": "dcs-1",
                    "ip": "10.0.0.20",
                    "domain_name": "redis-x.dcs.myhuaweicloud.com"
                }),
                fetched_at: now,
            },
            CloudResource {
                provider: "huawei".into(),
                account_id: "acc".into(),
                resource_type: "rocketmq".into(),
                resource_id: "mq-1".into(),
                name: "mq-1".into(),
                region: "cn-north-4".into(),
                status: Some("RUNNING".into()),
                data: serde_json::json!({
                    "instance_id": "mq-1",
                    "namesrv_address": "10.0.0.30:8100"
                }),
                fetched_at: now,
            },
        ];
        let service_instances = vec![ServiceInstance {
            registry_id: "reg".into(),
            namespace: "public".into(),
            group: "DEFAULT_GROUP".into(),
            service: "device".into(),
            ip: "10.0.0.10".into(),
            port: 99,
            healthy: true,
            enabled: true,
            weight: Some(1.0),
            cluster: "DEFAULT".into(),
            metadata: BTreeMap::new(),
            fetched_at: now,
        }];
        let configs = vec![RegistryConfig {
            registry_id: "reg".into(),
            namespace: "prod".into(),
            group: "DEFAULT_GROUP".into(),
            data_id: "device-prod.yml".into(),
            config_type: "yaml".into(),
            app_name: None,
            description: None,
            content: "redis: redis-x.dcs.myhuaweicloud.com\nmq: mq-a-lan.ienergon.com\n".into(),
            md5: None,
            fetched_at: now,
        }];
        let mut resolved = BTreeMap::new();
        resolved.insert("mq-a-lan.ienergon.com".to_string(), vec!["10.0.0.30".to_string()]);
        let mut graph = build_topology_graph(
            &accounts,
            &instances,
            &resources,
            &[],
            &[],
            &service_instances,
        );
        attach_config_reference_edges(
            &mut graph,
            &instances,
            &resources,
            &[],
            &service_instances,
            &configs,
            &resolved,
        );
        let edges: Vec<&TopologyEdge> = graph
            .edges
            .iter()
            .filter(|e| e.kind == "uses_middleware")
            .collect();
        assert_eq!(edges.len(), 2, "{edges:?}");
        assert!(edges.iter().any(|e| e.target == "cloud_dcs:acc:dcs-1"));
        assert!(edges.iter().any(|e| e.target == "cloud_rocketmq:acc:mq-1"));
    }
}

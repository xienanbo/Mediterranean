export interface TopologyNode {
  id: string;
  kind: string;
  label: string;
  sublabel: string | null;
  meta: Record<string, string>;
}

export interface TopologyEdge {
  source: string;
  target: string;
  kind: string;
  label: string | null;
  meta?: Record<string, string>;
}

export interface TopologyGraph {
  nodes: TopologyNode[];
  edges: TopologyEdge[];
  generated_at: string;
}

export interface NodeMetricSample {
  node_id: string;
  source: string;
  cpu_percent: number | null;
  memory_percent: number | null;
  memory_used_kb: number | null;
  memory_total_kb: number | null;
  connections: number | null;
  disk_read_bps: number | null;
  disk_write_bps: number | null;
  net_rx_bps: number | null;
  net_tx_bps: number | null;
  collected_at: string;
}

export interface TopologyTraffic {
  source: string;
  target: string;
  kind: string;
  connections: number;
  out_bps: number;
  in_bps: number;
  label: string | null;
}

export interface ArchitectureRuntime {
  metrics: NodeMetricSample[];
  traffic: TopologyTraffic[];
  collected_at: string;
  warnings: string[];
}

export interface RegistryConfig {
  registry_id: string;
  namespace: string;
  group: string;
  data_id: string;
  config_type: string;
  app_name: string | null;
  description: string | null;
  content: string;
  md5: string | null;
  fetched_at: string;
}


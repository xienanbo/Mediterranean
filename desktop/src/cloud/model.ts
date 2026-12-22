export interface CloudAccount {
  id: string;
  name: string;
  provider: string;
  access_key_id: string;
  regions: string[];
  created_at: string;
  updated_at: string;
}

export interface CloudInstance {
  provider: string;
  account_id: string;
  instance_id: string;
  name: string;
  region: string;
  zone: string | null;
  instance_type: string | null;
  status: string;
  public_ip: string | null;
  private_ip: string | null;
  os_name: string | null;
  tags: Record<string, string>;
  fetched_at: string;
  linked_host_id: string | null;
  linked_host_name: string | null;
  link_reason: string | null;
}

export interface CloudResource {
  provider: string;
  account_id: string;
  resource_type: string;
  resource_id: string;
  name: string;
  region: string;
  status: string | null;
  data: Record<string, unknown>;
  fetched_at: string;
}

export interface CloudCostItem {
  product: string;
  amount: number;
}

export interface CloudCostRecord {
  account_id: string;
  provider: string;
  period: string;
  currency: string;
  total: number;
  by_product: CloudCostItem[];
  fetched_at: string;
}

export interface CloudSyncResult {
  account_id: string;
  account_name: string;
  provider: string;
  regions: string[];
  instance_count: number;
  resource_count: number;
  linked_count: number;
  fetched_at: string;
  cost: CloudCostRecord | null;
  cost_error: string | null;
}

export const PROVIDER_NAMES: Record<string, string> = {
  aliyun: "阿里云",
  huawei: "华为云",
  tencent: "腾讯云",
};

export const RESOURCE_GROUPS: { type: string; label: string }[] = [
  { type: "evs", label: "云硬盘" },
  { type: "eip", label: "弹性公网 IP" },
  { type: "elb", label: "负载均衡" },
  { type: "listener", label: "监听器" },
  { type: "certificate", label: "SSL 证书" },
  { type: "hss_host", label: "HSS 主机" },
  { type: "rds", label: "RDS" },
  { type: "dcs", label: "Redis 实例" },
  { type: "dcs_node", label: "Redis 节点" },
  { type: "rocketmq", label: "RocketMQ" },
  { type: "smn_topic", label: "SMN 主题" },
  { type: "obs_bucket", label: "OBS 桶" },
  { type: "kms_key", label: "KMS 密钥" },
  { type: "keypair", label: "SSH 密钥对" },
  { type: "vpc", label: "VPC" },
  { type: "subnet", label: "子网" },
  { type: "security_group", label: "安全组" },
];

export function providerLabel(provider: string): string {
  return PROVIDER_NAMES[provider] ?? provider;
}

export function currentPeriod(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  return `${now.getFullYear()}-${month}`;
}

export function strField(data: Record<string, unknown>, key: string): string {
  const value = data[key];
  if (value === null || value === undefined) return "-";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

export function attachmentsOf(
  data: Record<string, unknown>,
): { server_id?: string; device?: string }[] {
  const raw = data.attachments;
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((item): item is Record<string, unknown> => typeof item === "object" && item !== null)
    .map((item) => ({
      server_id: typeof item.server_id === "string" ? item.server_id : undefined,
      device: typeof item.device === "string" ? item.device : undefined,
    }));
}

export function resourceSummary(data: Record<string, unknown>): string {
  const parts: string[] = [];
  for (const [key, value] of Object.entries(data)) {
    if (value === null || value === undefined) continue;
    if (typeof value === "object") continue;
    parts.push(`${key}=${String(value)}`);
    if (parts.length >= 4) break;
  }
  return parts.length > 0 ? parts.join(" · ") : "-";
}

export function instanceKey(inst: CloudInstance): string {
  return `${inst.account_id}-${inst.instance_id}`;
}

export function resourceKey(res: CloudResource): string {
  return `${res.account_id}-${res.resource_type}-${res.resource_id}`;
}

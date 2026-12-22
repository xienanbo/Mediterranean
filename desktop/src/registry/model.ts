export interface RegistrySource {
  id: string;
  name: string;
  provider: string;
  server_url: string;
  username: string | null;
  created_at: string;
  updated_at: string;
}

export interface RegistrySyncResult {
  source_id: string;
  source_name: string;
  provider: string;
  server_url: string;
  namespaces: string[];
  service_count: number;
  instance_count: number;
  healthy_count: number;
  config_count: number;
  fetched_at: string;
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

export interface ServiceSummary {
  registry_id: string;
  registry_name: string;
  namespace: string;
  group: string;
  service: string;
  instance_count: number;
  healthy_count: number;
}

export interface ServiceInstance {
  registry_id: string;
  namespace: string;
  group: string;
  service: string;
  ip: string;
  port: number;
  healthy: boolean;
  enabled: boolean;
  weight: number | null;
  cluster: string;
  metadata: Record<string, string>;
  fetched_at: string;
  linked_host_id: string | null;
  linked_host_name: string | null;
  link_reason: string | null;
}

export function configKey(config: RegistryConfig): string {
  return `${config.namespace}\u0000${config.group}\u0000${config.data_id}`;
}

export function serviceKey(svc: ServiceSummary): string {
  return `${svc.registry_id}\u0000${svc.namespace}\u0000${svc.group}\u0000${svc.service}`;
}

export function instanceMatchesService(
  inst: ServiceInstance,
  svc: ServiceSummary,
): boolean {
  return (
    inst.registry_id === svc.registry_id &&
    inst.namespace === svc.namespace &&
    inst.group === svc.group &&
    inst.service === svc.service
  );
}

export function formatBytes(text: string): string {
  const bytes = new TextEncoder().encode(text).length;
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`;
}

import { describe, expect, it } from "vitest";
import { configKey, formatBytes, instanceMatchesService, serviceKey } from "./model";
import type { RegistryConfig, ServiceInstance, ServiceSummary } from "./model";

const service: ServiceSummary = {
  registry_id: "reg-1",
  registry_name: "nacos",
  namespace: "dev",
  group: "DEFAULT_GROUP",
  service: "order",
  instance_count: 2,
  healthy_count: 2,
};

const instance: ServiceInstance = {
  registry_id: "reg-1",
  namespace: "dev",
  group: "DEFAULT_GROUP",
  service: "order",
  ip: "10.0.0.1",
  port: 8080,
  healthy: true,
  enabled: true,
  weight: null,
  cluster: "DEFAULT",
  metadata: {},
  fetched_at: "2026-01-01T00:00:00Z",
  linked_host_id: null,
  linked_host_name: null,
  link_reason: null,
};

const config: RegistryConfig = {
  registry_id: "reg-1",
  namespace: "dev",
  group: "DEFAULT_GROUP",
  data_id: "app.yaml",
  config_type: "yaml",
  app_name: null,
  description: null,
  content: "a: 1",
  md5: null,
  fetched_at: "2026-01-01T00:00:00Z",
};

describe("registry/model", () => {
  it("builds composite keys", () => {
    expect(serviceKey(service)).toBe("reg-1\u0000dev\u0000DEFAULT_GROUP\u0000order");
    expect(configKey(config)).toBe("dev\u0000DEFAULT_GROUP\u0000app.yaml");
  });

  it("matches instances to services by identity fields", () => {
    expect(instanceMatchesService(instance, service)).toBe(true);
    expect(instanceMatchesService({ ...instance, service: "pay" }, service)).toBe(false);
  });

  it("formats UTF-8 byte sizes", () => {
    expect(formatBytes("abc")).toBe("3 B");
    expect(formatBytes("a".repeat(2048))).toBe("2.0 KB");
  });
});

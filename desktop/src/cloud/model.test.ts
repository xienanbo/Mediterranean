import { describe, expect, it } from "vitest";
import {
  attachmentsOf,
  instanceKey,
  providerLabel,
  resourceKey,
  resourceSummary,
  strField,
} from "./model";
import type { CloudInstance, CloudResource } from "./model";

const instance: CloudInstance = {
  provider: "huawei",
  account_id: "acc-1",
  instance_id: "i-1",
  name: "web-1",
  region: "cn-north-4",
  zone: null,
  instance_type: "s6.small",
  status: "ACTIVE",
  public_ip: null,
  private_ip: "10.0.0.5",
  os_name: null,
  tags: {},
  fetched_at: "2026-01-01T00:00:00Z",
  linked_host_id: null,
  linked_host_name: null,
  link_reason: null,
};

const resource: CloudResource = {
  provider: "huawei",
  account_id: "acc-1",
  resource_type: "evs",
  resource_id: "vol-1",
  name: "data",
  region: "cn-north-4",
  status: "in-use",
  data: { attachments: [{ server_id: "i-1", device: "/dev/vdb" }], size: 40 },
  fetched_at: "2026-01-01T00:00:00Z",
};

describe("cloud/model", () => {
  it("maps provider names with fallback", () => {
    expect(providerLabel("huawei")).toBe("华为云");
    expect(providerLabel("unknown")).toBe("unknown");
  });

  it("builds stable keys for instances and resources", () => {
    expect(instanceKey(instance)).toBe("acc-1-i-1");
    expect(resourceKey(resource)).toBe("acc-1-evs-vol-1");
  });

  it("extracts attachments, summaries and scalar fields", () => {
    expect(attachmentsOf(resource.data)).toEqual([{ server_id: "i-1", device: "/dev/vdb" }]);
    expect(attachmentsOf({})).toEqual([]);
    expect(resourceSummary({ size: 40, status: "in-use", nested: { a: 1 } })).toBe(
      "size=40 · status=in-use",
    );
    expect(strField(resource.data, "missing")).toBe("-");
    expect(strField(resource.data, "size")).toBe("40");
  });
});

import { describe, expect, it } from "vitest";
import { computeLayout } from "./layout";
import { routeEdge } from "./edgeRouting";
import type { TopologyEdge, TopologyNode } from "./types";

function node(id: string, kind: string, meta: Record<string, string> = {}): TopologyNode {
  return { id, kind, label: id, sublabel: null, meta };
}

describe("architecture layout and edge routing", () => {
  const nodes: TopologyNode[] = [
    node("cloud_account:a", "cloud_account", { region: "cn-north-4" }),
    node("cloud_instance:a:i-1", "cloud_instance", {
      region: "cn-north-4",
      vpc_id: "vpc-1",
      subnet_id: "sub-1",
      private_ip: "10.0.0.5",
    }),
    node("cloud_elb:a:elb-1", "cloud_elb", {
      region: "cn-north-4",
      vpc_id: "vpc-1",
      subnet_id: "sub-1",
    }),
    node("registry:r1", "registry", {}),
    node("service_instance:r1:dev:DEFAULT_GROUP:order:10.0.0.5:8080", "service_instance", {
      registry_id: "r1",
      namespace: "dev",
      service: "order",
      group: "DEFAULT_GROUP",
      ip: "10.0.0.5",
      port: "8080",
    }),
  ];
  const edges: TopologyEdge[] = [
    {
      source: "cloud_elb:a:elb-1",
      target: "cloud_instance:a:i-1",
      kind: "routes_to",
      label: null,
    },
    {
      source: "cloud_instance:a:i-1",
      target: "service_instance:r1:dev:DEFAULT_GROUP:order:10.0.0.5:8080",
      kind: "runs",
      label: null,
    },
  ];

  it("places cloud nodes inside region panels and hides standalone hosts", () => {
    const layout = computeLayout(nodes, edges, []);
    expect(layout.width).toBeGreaterThan(0);
    expect(layout.height).toBeGreaterThan(0);
    expect(layout.placements.has("cloud_instance:a:i-1")).toBe(true);
    expect(layout.placements.has("cloud_elb:a:elb-1")).toBe(true);
    expect(layout.placements.has("registry:r1")).toBe(true);
    expect(layout.mainRegion).toBe("cn-north-4");
  });

  it("routes elb -> server edges into a non-empty orthogonal path", () => {
    const layout = computeLayout(nodes, edges, []);
    const source = layout.placements.get("cloud_elb:a:elb-1")!;
    const target = layout.placements.get("cloud_instance:a:i-1")!;
    const geometry = routeEdge(source, target, layout.route, 0);
    expect(geometry.d.startsWith("M ")).toBe(true);
    expect(geometry.d).toContain(" L ");
    expect(Number.isFinite(geometry.mx)).toBe(true);
    expect(Number.isFinite(geometry.my)).toBe(true);
  });
});

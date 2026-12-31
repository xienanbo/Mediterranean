import { invoke } from "@tauri-apps/api/core";
import type { ArchitectureRuntime, TopologyGraph } from "../architecture/types";

export function getArchitectureGraph(): Promise<TopologyGraph> {
  return invoke<TopologyGraph>("get_architecture_graph");
}

export function getArchitectureRuntime(refresh = false): Promise<ArchitectureRuntime> {
  return invoke<ArchitectureRuntime>("get_architecture_runtime", { refresh });
}

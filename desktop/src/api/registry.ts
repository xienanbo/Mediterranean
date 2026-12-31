import { invoke } from "@tauri-apps/api/core";
import type {
  RegistryConfig,
  RegistrySource,
  RegistrySyncResult,
  ServiceInstance,
  ServiceSummary,
} from "../registry/model";

export interface RegistrySourceInput {
  name: string;
  provider: string;
  serverUrl: string;
  username: string | null;
  password: string | null;
}

export interface RegistrySourceUpdateInput extends RegistrySourceInput {
  sourceRef: string;
}

export interface RegistrySourceTestInput {
  existingId: string | null;
  provider: string;
  serverUrl: string;
  username: string | null;
  password: string | null;
}

export function listRegistrySources(): Promise<RegistrySource[]> {
  return invoke<RegistrySource[]>("list_registry_sources");
}

export function addRegistrySource(input: RegistrySourceInput): Promise<RegistrySource> {
  return invoke<RegistrySource>("add_registry_source", { ...input });
}

export function updateRegistrySource(input: RegistrySourceUpdateInput): Promise<RegistrySource> {
  return invoke<RegistrySource>("update_registry_source", { ...input });
}

export function removeRegistrySource(sourceRef: string): Promise<RegistrySource> {
  return invoke<RegistrySource>("remove_registry_source", { sourceRef });
}

export function testRegistrySource(sourceRef: string): Promise<string> {
  return invoke<string>("test_registry_source", { sourceRef });
}

export function testRegistrySourceDraft(input: RegistrySourceTestInput): Promise<string> {
  return invoke<string>("test_registry_source_draft", { ...input });
}

export function syncRegistry(sourceRef: string | null): Promise<RegistrySyncResult[]> {
  return invoke<RegistrySyncResult[]>("sync_registry", { sourceRef });
}

export function listRegistryInstances(sourceRef: string | null): Promise<ServiceInstance[]> {
  return invoke<ServiceInstance[]>("list_registry_instances", { sourceRef });
}

export function listRegistryServices(sourceRef: string | null): Promise<ServiceSummary[]> {
  return invoke<ServiceSummary[]>("list_registry_services", { sourceRef });
}

export function listRegistryConfigs(
  sourceRef: string | null,
  namespace: string | null,
): Promise<RegistryConfig[]> {
  return invoke<RegistryConfig[]>("list_registry_configs", { sourceRef, namespace });
}

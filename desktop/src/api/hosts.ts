import { invoke } from "@tauri-apps/api/core";
import type { ExecResult, Host, ImportSummary, KnownHost, PolicyRule } from "./types";

export interface HostCredentialFields {
  password?: string | null;
  identityFile?: string | null;
  passphrase?: string | null;
}

export interface HostFormInput extends HostCredentialFields {
  name: string;
  address: string;
  port: number;
  username: string;
  tags: string[];
}

export interface HostUpdateInput extends HostFormInput {
  hostRef: string;
}

export interface HostTestDraftInput extends HostCredentialFields {
  existingId: string | null;
  address: string;
  port: number;
  username: string;
}

export interface ExecCommandParams {
  hostRef: string;
  command: string;
  sessionId?: string | null;
}

export function listHosts(): Promise<Host[]> {
  return invoke<Host[]>("list_hosts");
}

export function addHost(input: HostFormInput): Promise<Host> {
  return invoke<Host>("add_host", { ...input });
}

export function updateHost(input: HostUpdateInput): Promise<Host> {
  return invoke<Host>("update_host", { ...input });
}

export function removeHost(hostRef: string): Promise<void> {
  return invoke("remove_host", { hostRef });
}

export function testHost(hostRef: string): Promise<string> {
  return invoke<string>("test_host", { hostRef });
}

export function testHostDraft(input: HostTestDraftInput): Promise<string> {
  return invoke<string>("test_host_draft", { ...input });
}

export function importSshConfig(file: string | null = null): Promise<ImportSummary> {
  return invoke<ImportSummary>("import_ssh_config", { file });
}

export function listKnownHosts(): Promise<KnownHost[]> {
  return invoke<KnownHost[]>("list_known_hosts");
}

export function removeKnownHost(host: string, port: number): Promise<void> {
  return invoke("remove_known_host", { host, port });
}

export function policyRules(): Promise<PolicyRule[]> {
  return invoke<PolicyRule[]>("policy_rules");
}

export function execCommand(params: ExecCommandParams): Promise<ExecResult> {
  return invoke<ExecResult>("exec_command", { ...params });
}

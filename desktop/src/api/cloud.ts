import { invoke } from "@tauri-apps/api/core";
import type {
  CloudAccount,
  CloudCostRecord,
  CloudFinanceOverview,
  CloudInstance,
  CloudResource,
  CloudSyncResult,
} from "../cloud/model";

export interface CloudAccountDraft {
  provider: string;
  accessKeyId: string;
  secretAccessKey: string | null;
  regions: string[];
}

export interface CloudAccountInput extends CloudAccountDraft {
  name: string;
}

export interface CloudAccountUpdateInput extends CloudAccountInput {
  accountRef: string;
}

export interface CloudAccountTestInput extends CloudAccountDraft {
  existingId: string | null;
}

export function listCloudAccounts(): Promise<CloudAccount[]> {
  return invoke<CloudAccount[]>("list_cloud_accounts");
}

export function addCloudAccount(input: CloudAccountInput): Promise<CloudAccount> {
  return invoke<CloudAccount>("add_cloud_account", { ...input });
}

export function updateCloudAccount(input: CloudAccountUpdateInput): Promise<CloudAccount> {
  return invoke<CloudAccount>("update_cloud_account", { ...input });
}

export function removeCloudAccount(accountRef: string): Promise<void> {
  return invoke("remove_cloud_account", { accountRef });
}

export function testCloudAccount(accountRef: string): Promise<string> {
  return invoke<string>("test_cloud_account", { accountRef });
}

export function testCloudAccountDraft(input: CloudAccountTestInput): Promise<string> {
  return invoke<string>("test_cloud_account_draft", { ...input });
}

export function listCloudInstances(accountRef: string | null): Promise<CloudInstance[]> {
  return invoke<CloudInstance[]>("list_cloud_instances", { accountRef });
}

export function listCloudResources(accountRef: string | null): Promise<CloudResource[]> {
  return invoke<CloudResource[]>("list_cloud_resources", { accountRef });
}

export function getCloudCost(
  accountRef: string,
  period: string,
  refresh = false,
): Promise<CloudCostRecord> {
  return invoke<CloudCostRecord>("get_cloud_cost", { accountRef, period, refresh });
}

export function getCloudFinance(
  accountRef: string,
  refresh = false,
): Promise<CloudFinanceOverview | null> {
  return invoke<CloudFinanceOverview | null>("get_cloud_finance", { accountRef, refresh });
}

export type { CloudSyncResult };

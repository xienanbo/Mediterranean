import type { CloudAccount } from "../cloud/model";
import type { RegistrySource } from "../registry/model";
import type { JenkinsJobNaming } from "../api/types";

export interface CloudTreeItem {
  key: string;
  label: string;
}

export interface CloudTreeGroup {
  type: string;
  label: string;
  count: number;
  visibleItems: CloudTreeItem[];
  show: boolean;
}

export interface CloudNode {
  account: CloudAccount;
  accountLabel: string;
  accountMatches: boolean;
  groups: CloudTreeGroup[];
  show: boolean;
}

export type RegistryPage = readonly ["services" | "configs", string];

export interface RegistryNode {
  source: RegistrySource;
  sourceLabel: string;
  pages: RegistryPage[];
  show: boolean;
}

export interface JenkinsGroupNode {
  key: string;
  label: string;
  jobs: JenkinsJobNaming[];
  visibleJobs: JenkinsJobNaming[];
  displayCount: number;
  show: boolean;
}

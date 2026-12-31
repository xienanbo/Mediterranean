import type { CloudAccount } from "./cloud/model";
import type { RegistrySource } from "./registry/model";
import type {
  GitLabAccountInfo,
  GitRepoInfo,
  JenkinsJobNaming,
  JenkinsServerInfo,
} from "./api/types";

export type {
  GitLabAccountInfo,
  GitLabSyncFailure,
  GitLabSyncProgress,
  GitLabSyncResult,
  GitRepoInfo,
  JenkinsJobNaming,
  JenkinsServerInfo,
} from "./api/types";

export type ResourceSelection =
  | { kind: "host" }
  | {
      kind: "cloud";
      accountId: string;
      resourceType: string | null;
      itemKey: string | null;
    }
  | { kind: "registry"; sourceId: string; page: "services" | "configs" }
  | { kind: "gitlab"; repoId: string | null }
  | { kind: "jenkins"; groupKey: string | null; jobId: string | null };

/** Jenkins project group key: Dashboard view first, folder path as fallback. */
export function jenkinsGroupKey(job: JenkinsJobNaming): string {
  const index = job.full_name.lastIndexOf("/");
  const folder = index >= 0 ? job.full_name.slice(0, index) : "";
  const group = (job.group ?? "").trim() || folder;
  return `${job.server_id}::${group}`;
}

export function jenkinsGroupLabel(key: string): string {
  const index = key.indexOf("::");
  const group = index >= 0 ? key.slice(index + 2) : key;
  return group || "其他";
}

export type ResourceAction = "edit" | "sync" | "test" | "delete";

export type ResourceActionTarget =
  | { kind: "cloud"; account: CloudAccount }
  | { kind: "registry"; source: RegistrySource }
  | { kind: "git"; repo: GitRepoInfo }
  | { kind: "gitlab"; account: GitLabAccountInfo }
  | { kind: "jenkins"; server: JenkinsServerInfo };

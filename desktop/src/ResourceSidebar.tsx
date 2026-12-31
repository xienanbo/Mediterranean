import { useCallback, useEffect, useMemo, useState } from "react";
import { listCloudAccounts, listCloudInstances, listCloudResources } from "./api/cloud";
import { listRegistrySources } from "./api/registry";
import {
  listGitLabAccounts,
  listGitRepoCommitCounts,
  listGitRepos,
  listJenkinsJobs,
  listJenkinsServers,
} from "./api/release";
import { useDataChanged } from "./hooks/useDataChanged";
import { onResourcesChanged } from "./lib/resourceEvents";
import OverlayScroll from "./OverlayScroll";
import { ContextMenu, SidebarPanel, contextMenuPosition } from "./Sidebar";
import type { ContextMenuItem } from "./Sidebar";
import { RESOURCE_GROUPS, instanceKey, providerLabel, resourceKey } from "./cloud/model";
import type { CloudAccount, CloudInstance, CloudResource } from "./cloud/model";
import type { RegistrySource } from "./registry/model";
import type { Host } from "./workspace/types";
import { jenkinsGroupKey, jenkinsGroupLabel } from "./resources";
import { HostTree } from "./sidebar/HostTree";
import { CloudTree } from "./sidebar/CloudTree";
import { RegistryTree } from "./sidebar/RegistryTree";
import { GitLabTree } from "./sidebar/GitLabTree";
import { JenkinsTree } from "./sidebar/JenkinsTree";
import type {
  GitLabAccountInfo,
  GitRepoInfo,
  JenkinsJobNaming,
  JenkinsServerInfo,
  ResourceAction,
  ResourceActionTarget,
  ResourceSelection,
} from "./resources";

interface ResourceSidebarProps {
  width: number;
  onResizeStart: (event: React.MouseEvent) => void;
  selection: ResourceSelection;
  onSelect: (selection: ResourceSelection) => void;
  onOpenAddCenter: () => void;
  onResourceAction: (action: ResourceAction, target: ResourceActionTarget) => void;
  hosts: Host[];
  tabs: { host: Host }[];
  activeHostId: string | null;
  selectedHostIds: string[];
  onSelectHostGroup: () => void;
  onHostClick: (event: React.MouseEvent, host: Host) => void;
  onHostDoubleClick: (event: React.MouseEvent, host: Host) => void;
  onHostMouseDown: (event: React.MouseEvent<HTMLLIElement>, index: number) => void;
  onHostContextMenu: (event: React.MouseEvent, host: Host) => void;
  onClearHostSelection: () => void;
  onRefreshHosts: () => void;
  onImportSsh: () => void;
}

function cloudAccountLabel(account: CloudAccount): string {
  const provider = providerLabel(account.provider);
  if (
    account.name.trim().toLowerCase() === account.provider.toLowerCase() ||
    account.name.trim() === provider
  ) {
    return provider;
  }
  return `${provider}（${account.name}）`;
}

export default function ResourceSidebar({
  width,
  onResizeStart,
  selection,
  onSelect,
  onOpenAddCenter,
  onResourceAction,
  hosts,
  tabs,
  activeHostId,
  selectedHostIds,
  onSelectHostGroup,
  onHostClick,
  onHostDoubleClick,
  onHostMouseDown,
  onHostContextMenu,
  onClearHostSelection,
  onRefreshHosts,
  onImportSsh,
}: ResourceSidebarProps) {
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [query, setQuery] = useState("");
  const [accounts, setAccounts] = useState<CloudAccount[]>([]);
  const [instances, setInstances] = useState<CloudInstance[]>([]);
  const [cloudResources, setCloudResources] = useState<CloudResource[]>([]);
  const [registrySources, setRegistrySources] = useState<RegistrySource[]>([]);
  const [gitRepos, setGitRepos] = useState<GitRepoInfo[]>([]);
  const [repoCommitCounts, setRepoCommitCounts] = useState<Record<string, number>>({});
  const [gitlabAccounts, setGitlabAccounts] = useState<GitLabAccountInfo[]>([]);
  const [jenkinsJobs, setJenkinsJobs] = useState<JenkinsJobNaming[]>([]);
  const [jenkinsServers, setJenkinsServers] = useState<JenkinsServerInfo[]>([]);
  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    items: ContextMenuItem[];
  } | null>(null);

  const loadResources = useCallback(async () => {
    const [
      accountList,
      instanceList,
      resourceList,
      sourceList,
      repoList,
      gitlabAccountList,
      jobList,
      serverList,
    ] = await Promise.all([
      listCloudAccounts().catch(() => [] as CloudAccount[]),
      listCloudInstances(null).catch(() => [] as CloudInstance[]),
      listCloudResources(null).catch(() => [] as CloudResource[]),
      listRegistrySources().catch(() => [] as RegistrySource[]),
      listGitRepos().catch(() => [] as GitRepoInfo[]),
      listGitLabAccounts().catch(() => [] as GitLabAccountInfo[]),
      listJenkinsJobs({ env: null, service: null, search: null }).catch(
        () => [] as JenkinsJobNaming[],
      ),
      listJenkinsServers().catch(() => [] as JenkinsServerInfo[]),
    ]);
    setAccounts(accountList);
    setInstances(instanceList);
    setCloudResources(resourceList);
    setRegistrySources(sourceList);
    setGitRepos(repoList);
    void listGitRepoCommitCounts()
      .then((list) => {
        const counts: Record<string, number> = {};
        for (const item of list) counts[item.repo_id] = item.commits;
        setRepoCommitCounts(counts);
      })
      .catch(() => {});
    setGitlabAccounts(gitlabAccountList);
    setJenkinsJobs(jobList);
    setJenkinsServers(serverList);
  }, []);

  function openMenu(
    event: React.MouseEvent,
    items: ContextMenuItem[],
    estimatedHeight = 110,
  ) {
    event.preventDefault();
    event.stopPropagation();
    const position = contextMenuPosition(event, estimatedHeight);
    setMenu({ ...position, items });
  }

  useEffect(() => {
    void loadResources();
  }, [loadResources]);

  useDataChanged(["cloud.assets", "registry", "jenkins", "gitlab", "git.fetch"], () => {
    void loadResources();
  });

  useEffect(() => {
    return onResourcesChanged(() => {
      void loadResources();
    });
  }, [loadResources]);

  const selectionKey =
    selection.kind === "host"
      ? "host"
      : selection.kind === "cloud"
        ? `cloud:${selection.accountId}:${selection.resourceType ?? ""}:${selection.itemKey ?? ""}`
        : selection.kind === "registry"
          ? `registry:${selection.sourceId}:${selection.page}`
          : selection.kind === "gitlab"
            ? `gitlab:${selection.repoId ?? ""}`
            : `jenkins:${selection.groupKey ?? ""}:${selection.jobId ?? ""}`;

  useEffect(() => {
    setExpanded((prev) => {
      const next = { ...prev };
      let changed = false;
      const open = (key: string) => {
        if (!next[key]) {
          next[key] = true;
          changed = true;
        }
      };
      // Only auto-expand ancestors for deep selections initiated outside the
      // tree (e.g. clicking a resource row / Jenkins build button in the main
      // pane). Plain node clicks toggle their own expansion and must not be
      // re-opened here, otherwise collapsing a node jumps back open.
      if (
        selection.kind === "cloud" &&
        selection.resourceType &&
        selection.itemKey
      ) {
        open(`cloud:${selection.accountId}`);
        open(`cloud:${selection.accountId}:type:${selection.resourceType}`);
      } else if (
        selection.kind === "jenkins" &&
        selection.groupKey &&
        selection.jobId
      ) {
        open("jenkins");
        open(`jenkins:group:${selection.groupKey}`);
      }
      return changed ? next : prev;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectionKey]);

  function toggle(key: string) {
    setExpanded((prev) => ({ ...prev, [key]: !prev[key] }));
  }

  const instancesByAccount = useMemo(() => {
    const map = new Map<string, CloudInstance[]>();
    for (const instance of instances) {
      const list = map.get(instance.account_id) ?? [];
      list.push(instance);
      map.set(instance.account_id, list);
    }
    return map;
  }, [instances]);

  const resourcesByAccount = useMemo(() => {
    const map = new Map<string, CloudResource[]>();
    for (const resource of cloudResources) {
      const list = map.get(resource.account_id) ?? [];
      list.push(resource);
      map.set(resource.account_id, list);
    }
    return map;
  }, [cloudResources]);

  const jenkinsGroups = useMemo(() => {
    const map = new Map<string, { key: string; label: string; jobs: JenkinsJobNaming[] }>();
    for (const job of jenkinsJobs) {
      const key = jenkinsGroupKey(job);
      let group = map.get(key);
      if (!group) {
        group = { key, label: jenkinsGroupLabel(key), jobs: [] };
        map.set(key, group);
      }
      group.jobs.push(job);
    }
    return Array.from(map.values()).sort((a, b) => a.label.localeCompare(b.label));
  }, [jenkinsJobs]);

  const trimmedQuery = query.trim();
  const searching = trimmedQuery.length > 0;
  const sshOpen = searching ? true : expanded.ssh === true;
  const needle = trimmedQuery.toLowerCase();
  const matches = (value: string | null | undefined) =>
    !searching || (value ?? "").toLowerCase().includes(needle);

  const sshMatchesSelf = matches("ssh") || matches("主机");
  const visibleHosts =
    !searching || sshMatchesSelf
      ? hosts
      : hosts.filter(
          (host) =>
            matches(host.name) ||
            matches(`${host.username}@${host.address}:${host.port}`) ||
            matches(host.address) ||
            host.tags.some((tag) => matches(tag)),
        );
  const showSsh = !searching || sshMatchesSelf || visibleHosts.length > 0;

  const cloudNodes = accounts
    .map((account) => {
      const accountLabel = cloudAccountLabel(account);
      const accountSelfMatches =
        matches(accountLabel) ||
        matches(account.name) ||
        matches(providerLabel(account.provider)) ||
        matches(account.provider);
      const accountMatches = !searching || accountSelfMatches;
      const accountInstances = instancesByAccount.get(account.id) ?? [];
      const accountResources = resourcesByAccount.get(account.id) ?? [];
      const allGroups = [
        {
          type: "ecs",
          label: "ECS",
          items: accountInstances.map((inst) => ({
            key: instanceKey(inst),
            label: inst.name || inst.instance_id,
          })),
        },
        ...RESOURCE_GROUPS.filter((group) =>
          accountResources.some((item) => item.resource_type === group.type),
        ).map((group) => ({
          type: group.type,
          label: group.label,
          items: accountResources
            .filter((item) => item.resource_type === group.type)
            .map((item) => ({
              key: resourceKey(item),
              label: item.name || item.resource_id,
            })),
        })),
      ];
      const groups = allGroups
        .map((group) => {
          const groupSelfMatches = matches(group.label) || matches(group.type);
          const visibleItems =
            !searching || accountSelfMatches || groupSelfMatches
              ? group.items
              : group.items.filter(
                  (item) => matches(item.label) || matches(item.key),
                );
          const show =
            !searching || accountSelfMatches || groupSelfMatches || visibleItems.length > 0;
          return {
            ...group,
            count: searching ? visibleItems.length : group.items.length,
            visibleItems,
            show,
          };
        })
        .filter((group) => group.show);
      const show = !searching || accountSelfMatches || groups.length > 0;
      return { account, accountLabel, accountMatches, groups, show };
    })
    .filter((node) => node.show);

  const registryNodes = registrySources
    .map((source) => {
      const sourceLabel =
        source.name.trim().toLowerCase() === "nacos"
          ? "Nacos"
          : `Nacos（${source.name}）`;
      const sourceSelfMatches =
        matches(sourceLabel) ||
        matches(source.name) ||
        matches("nacos") ||
        matches(source.provider) ||
        matches(source.server_url);
      const pages = (
        [
          ["services", "服务列表"],
          ["configs", "配置列表"],
        ] as const
      ).filter(([, label]) => !searching || sourceSelfMatches || matches(label));
      const show = !searching || sourceSelfMatches || pages.length > 0;
      return { source, sourceLabel, pages, show };
    })
    .filter((node) => node.show);

  const gitlabSelfMatches = matches("gitlab");
  const filteredRepos =
    !searching || gitlabSelfMatches
      ? gitRepos
      : gitRepos.filter((repo) => matches(repo.name));
  const visibleRepos = useMemo(
    () =>
      filteredRepos.slice().sort((a, b) => {
        const ca = repoCommitCounts[a.id];
        const cb = repoCommitCounts[b.id];
        if (ca !== undefined && cb !== undefined && ca !== cb) return cb - ca;
        if (ca !== undefined && cb === undefined) return -1;
        if (ca === undefined && cb !== undefined) return 1;
        return a.name.localeCompare(b.name);
      }),
    [filteredRepos, repoCommitCounts],
  );
  const showGitLab = !searching || gitlabSelfMatches || visibleRepos.length > 0;

  const jenkinsSelfMatches = matches("jenkins");
  const visibleJenkinsGroups = jenkinsGroups
    .map((group) => {
      const groupSelfMatches = jenkinsSelfMatches || matches(group.label);
      const visibleJobs =
        !searching || groupSelfMatches
          ? group.jobs
          : group.jobs.filter(
              (job) => matches(job.name) || matches(job.full_name),
            );
      const show = !searching || groupSelfMatches || visibleJobs.length > 0;
      return {
        ...group,
        visibleJobs,
        displayCount: searching ? visibleJobs.length : group.jobs.length,
        show,
      };
    })
    .filter((group) => group.show);
  const showJenkins = !searching || jenkinsSelfMatches || visibleJenkinsGroups.length > 0;

  const hasAnyResult =
    showSsh ||
    cloudNodes.length > 0 ||
    registryNodes.length > 0 ||
    showGitLab ||
    showJenkins;

  return (
    <>
    <SidebarPanel
      width={width}
      onResizeStart={onResizeStart}
      resizerTitle="拖动调整左侧资源栏宽度"
      scroll={false}
      header={
        <div className="flex shrink-0 items-center gap-1.5 px-2 py-2">
          <div className="relative min-w-0 flex-1">
            <input
              className="w-full rounded border border-ink-600 bg-ink-800 py-1 pl-2 pr-6 text-xs text-slate-200 outline-none placeholder:text-slate-500 focus:border-sky-500"
              placeholder="搜索资源…"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery("")}
                title="清空搜索"
                className="absolute right-1 top-1/2 -translate-y-1/2 px-0.5 text-[10px] text-slate-500 hover:text-slate-200"
              >
                ✕
              </button>
            )}
          </div>
          <button
            type="button"
            onClick={onOpenAddCenter}
            className="shrink-0 rounded bg-sky-600 px-2 py-1 text-xs text-white hover:bg-sky-500"
          >
            添加资源
          </button>
        </div>
      }
    >
      <OverlayScroll>
      <div className="space-y-0.5 pb-3">
        <HostTree
          showSsh={showSsh}
          searching={searching}
          sshOpen={sshOpen}
          visibleHosts={visibleHosts}
          hosts={hosts}
          tabs={tabs}
          selection={selection}
          activeHostId={activeHostId}
          selectedHostIds={selectedHostIds}
          onToggle={() => {
            if (!searching) toggle("ssh");
          }}
          onSelectHostGroup={onSelectHostGroup}
          onRefreshHosts={onRefreshHosts}
          onImportSsh={onImportSsh}
          onClearHostSelection={onClearHostSelection}
          onHostClick={onHostClick}
          onHostDoubleClick={onHostDoubleClick}
          onHostMouseDown={onHostMouseDown}
          onHostContextMenu={onHostContextMenu}
        />

        <CloudTree
          cloudNodes={cloudNodes}
          searching={searching}
          expanded={expanded}
          toggle={toggle}
          selection={selection}
          onSelect={onSelect}
          openMenu={openMenu}
          onResourceAction={onResourceAction}
        />

        <RegistryTree
          registryNodes={registryNodes}
          searching={searching}
          expanded={expanded}
          toggle={toggle}
          selection={selection}
          onSelect={onSelect}
          openMenu={openMenu}
          onResourceAction={onResourceAction}
        />

        <GitLabTree
          showGitLab={showGitLab}
          searching={searching}
          expanded={expanded}
          toggle={toggle}
          gitlabAccounts={gitlabAccounts}
          gitRepos={gitRepos}
          visibleRepos={visibleRepos}
          selection={selection}
          onSelect={onSelect}
          openMenu={openMenu}
          onResourceAction={onResourceAction}
        />

        <JenkinsTree
          showJenkins={showJenkins}
          searching={searching}
          expanded={expanded}
          toggle={toggle}
          jenkinsServers={jenkinsServers}
          jenkinsJobs={jenkinsJobs}
          visibleJenkinsGroups={visibleJenkinsGroups}
          selection={selection}
          onSelect={onSelect}
          openMenu={openMenu}
          onResourceAction={onResourceAction}
        />

        {!hasAnyResult && (
          <div className="px-3 py-6 text-center text-[11px] text-slate-500">
            没有匹配的资源
          </div>
        )}
      </div>
      </OverlayScroll>
    </SidebarPanel>
    {menu && (
      <ContextMenu
        x={menu.x}
        y={menu.y}
        items={menu.items}
        onClose={() => setMenu(null)}
      />
    )}
    </>
  );
}

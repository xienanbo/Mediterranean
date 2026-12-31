import type { ContextMenuItem } from "../Sidebar";
import { AddItemIcon } from "../AddIcons";
import type {
  GitLabAccountInfo,
  GitRepoInfo,
  ResourceAction,
  ResourceActionTarget,
  ResourceSelection,
} from "../resources";
import { TreeRow } from "./TreeRow";

export function GitLabTree({
  showGitLab,
  searching,
  expanded,
  toggle,
  gitlabAccounts,
  gitRepos,
  visibleRepos,
  selection,
  onSelect,
  openMenu,
  onResourceAction,
}: {
  showGitLab: boolean;
  searching: boolean;
  expanded: Record<string, boolean>;
  toggle: (key: string) => void;
  gitlabAccounts: GitLabAccountInfo[];
  gitRepos: GitRepoInfo[];
  visibleRepos: GitRepoInfo[];
  selection: ResourceSelection;
  onSelect: (selection: ResourceSelection) => void;
  openMenu: (event: React.MouseEvent, items: ContextMenuItem[], estimatedHeight?: number) => void;
  onResourceAction: (action: ResourceAction, target: ResourceActionTarget) => void;
}) {
  return (
    <>
      {/* GitLab: level 1 -> level 2 repositories */}
      {showGitLab && (
        <>
          <TreeRow
            depth={0}
            label="GitLab"
            title="右键编辑/测试连接/同步项目/删除 GitLab 账号"
            icon={<AddItemIcon itemKey="git" size="xs" />}
            hasChildren
            expanded={searching ? true : expanded.gitlab === true}
            count={searching ? visibleRepos.length : gitRepos.length}
            active={selection.kind === "gitlab" && selection.repoId === null}
            onClick={() => {
              onSelect({ kind: "gitlab", repoId: null });
              if (!searching) toggle("gitlab");
            }}
            onToggle={() => {
              if (!searching) toggle("gitlab");
            }}
            onContextMenu={(event) => {
              if (gitlabAccounts.length === 0) return;
              const items: ContextMenuItem[] = [];
              gitlabAccounts.forEach((account, index) => {
                const suffix = gitlabAccounts.length > 1 ? `（${account.name}）` : "";
                items.push(
                  {
                    label: `编辑 GitLab${suffix}`,
                    separatorBefore: index > 0,
                    onClick: () => onResourceAction("edit", { kind: "gitlab", account }),
                  },
                  {
                    label: `测试连接${suffix}`,
                    onClick: () => onResourceAction("test", { kind: "gitlab", account }),
                  },
                  {
                    label: `同步项目${suffix}`,
                    onClick: () => onResourceAction("sync", { kind: "gitlab", account }),
                  },
                  {
                    label: `删除 GitLab 账号${suffix}`,
                    danger: true,
                    onClick: () => onResourceAction("delete", { kind: "gitlab", account }),
                  },
                );
              });
              openMenu(event, items, 32 * items.length + 10);
            }}
          />
          {(searching ? true : expanded.gitlab === true) && visibleRepos.length > 0 && (
            <div className="space-y-0.5 pb-1">
              {visibleRepos.map((repo) => (
                <TreeRow
                  key={repo.id}
                  depth={1}
                  label={repo.name}
                  title={`${repo.path} · 右键编辑/删除`}
                  active={selection.kind === "gitlab" && selection.repoId === repo.id}
                  onClick={() => onSelect({ kind: "gitlab", repoId: repo.id })}
                  onContextMenu={(event) =>
                    openMenu(
                      event,
                      [
                        {
                          label: "编辑仓库",
                          onClick: () => onResourceAction("edit", { kind: "git", repo }),
                        },
                        {
                          label: "删除仓库",
                          danger: true,
                          separatorBefore: true,
                          onClick: () => onResourceAction("delete", { kind: "git", repo }),
                        },
                      ],
                      80,
                    )
                  }
                />
              ))}
            </div>
          )}
        </>
      )}
    </>
  );
}

import type { ContextMenuItem } from "../Sidebar";
import { AddItemIcon } from "../AddIcons";
import type {
  JenkinsJobNaming,
  JenkinsServerInfo,
  ResourceAction,
  ResourceActionTarget,
  ResourceSelection,
} from "../resources";
import { TreeRow } from "./TreeRow";
import type { JenkinsGroupNode } from "./types";

export function JenkinsTree({
  showJenkins,
  searching,
  expanded,
  toggle,
  jenkinsServers,
  jenkinsJobs,
  visibleJenkinsGroups,
  selection,
  onSelect,
  openMenu,
  onResourceAction,
}: {
  showJenkins: boolean;
  searching: boolean;
  expanded: Record<string, boolean>;
  toggle: (key: string) => void;
  jenkinsServers: JenkinsServerInfo[];
  jenkinsJobs: JenkinsJobNaming[];
  visibleJenkinsGroups: JenkinsGroupNode[];
  selection: ResourceSelection;
  onSelect: (selection: ResourceSelection) => void;
  openMenu: (event: React.MouseEvent, items: ContextMenuItem[], estimatedHeight?: number) => void;
  onResourceAction: (action: ResourceAction, target: ResourceActionTarget) => void;
}) {
  return (
    <>
      {/* Jenkins: level 1 -> level 2 dashboard groups -> level 3 jobs */}
      {showJenkins && (
        <>
          <TreeRow
            depth={0}
            label="Jenkins"
            title="右键编辑/测试连接/删除 Jenkins"
            icon={<AddItemIcon itemKey="jenkins" size="xs" />}
            hasChildren
            expanded={searching ? true : expanded.jenkins === true}
            count={
              searching
                ? visibleJenkinsGroups.reduce((sum, group) => sum + group.displayCount, 0)
                : jenkinsJobs.length
            }
            active={
              selection.kind === "jenkins" &&
              selection.groupKey === null &&
              selection.jobId === null
            }
            onClick={() => {
              onSelect({ kind: "jenkins", groupKey: null, jobId: null });
              if (!searching) toggle("jenkins");
            }}
            onToggle={() => {
              if (!searching) toggle("jenkins");
            }}
            onContextMenu={(event) => {
              if (jenkinsServers.length === 0) return;
              const items: ContextMenuItem[] = [];
              jenkinsServers.forEach((server, index) => {
                const suffix = jenkinsServers.length > 1 ? `（${server.name}）` : "";
                items.push(
                  {
                    label: `编辑 Jenkins${suffix}`,
                    separatorBefore: index > 0,
                    onClick: () => onResourceAction("edit", { kind: "jenkins", server }),
                  },
                  {
                    label: `测试连接${suffix}`,
                    onClick: () => onResourceAction("test", { kind: "jenkins", server }),
                  },
                  {
                    label: `删除 Jenkins${suffix}`,
                    danger: true,
                    onClick: () => onResourceAction("delete", { kind: "jenkins", server }),
                  },
                );
              });
              openMenu(event, items, 30 * items.length + 10);
            }}
          />
          {(searching ? true : expanded.jenkins === true) && visibleJenkinsGroups.length > 0 && (
            <div className="space-y-0.5 pb-1">
              {visibleJenkinsGroups.map((group) => {
                const groupNode = `jenkins:group:${group.key}`;
                const groupOpen = searching ? true : expanded[groupNode] === true;
                return (
                  <div key={group.key}>
                    <TreeRow
                      depth={1}
                      label={group.label}
                      count={group.displayCount}
                      hasChildren
                      expanded={groupOpen}
                      active={
                        selection.kind === "jenkins" &&
                        selection.groupKey === group.key &&
                        selection.jobId === null
                      }
                      onClick={() => {
                        onSelect({
                          kind: "jenkins",
                          groupKey: group.key,
                          jobId: null,
                        });
                        if (!searching) toggle(groupNode);
                      }}
                      onToggle={() => {
                        if (!searching) toggle(groupNode);
                      }}
                    />
                    {groupOpen &&
                      group.visibleJobs.map((job) => (
                        <TreeRow
                          key={job.id}
                          depth={2}
                          label={job.name}
                          active={selection.kind === "jenkins" && selection.jobId === job.id}
                          title={job.full_name}
                          onClick={() =>
                            onSelect({
                              kind: "jenkins",
                              groupKey: group.key,
                              jobId: job.id,
                            })
                          }
                        />
                      ))}
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}
    </>
  );
}

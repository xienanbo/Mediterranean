import type { ContextMenuItem } from "../Sidebar";
import { AddItemIcon } from "../AddIcons";
import type { ResourceAction, ResourceActionTarget, ResourceSelection } from "../resources";
import { TreeRow } from "./TreeRow";
import type { RegistryNode } from "./types";

export function RegistryTree({
  registryNodes,
  searching,
  expanded,
  toggle,
  selection,
  onSelect,
  openMenu,
  onResourceAction,
}: {
  registryNodes: RegistryNode[];
  searching: boolean;
  expanded: Record<string, boolean>;
  toggle: (key: string) => void;
  selection: ResourceSelection;
  onSelect: (selection: ResourceSelection) => void;
  openMenu: (event: React.MouseEvent, items: ContextMenuItem[], estimatedHeight?: number) => void;
  onResourceAction: (action: ResourceAction, target: ResourceActionTarget) => void;
}) {
  return (
    <>
      {/* Nacos: level 1 source -> level 2 service/config list */}
      {registryNodes.map(({ source, sourceLabel, pages }) => {
        const sourceNode = `nacos:${source.id}`;
        const sourceOpen = searching ? true : expanded[sourceNode] === true;
        const activeSource =
          selection.kind === "registry" && selection.sourceId === source.id && !sourceOpen;
        return (
          <div key={source.id}>
            <TreeRow
              depth={0}
              label={sourceLabel}
              title={`Nacos · ${source.server_url} · 右键编辑/测试连接/删除`}
              icon={<AddItemIcon itemKey="nacos" size="xs" />}
              hasChildren
              expanded={sourceOpen}
              active={activeSource}
              onClick={() => {
                onSelect({ kind: "registry", sourceId: source.id, page: "services" });
                if (!searching) toggle(sourceNode);
              }}
              onToggle={() => {
                if (!searching) toggle(sourceNode);
              }}
              onContextMenu={(event) =>
                openMenu(
                  event,
                  [
                    {
                      label: "编辑注册中心",
                      onClick: () => onResourceAction("edit", { kind: "registry", source }),
                    },
                    {
                      label: "测试连接",
                      onClick: () => onResourceAction("test", { kind: "registry", source }),
                    },
                    {
                      label: "删除注册中心",
                      danger: true,
                      separatorBefore: true,
                      onClick: () => onResourceAction("delete", { kind: "registry", source }),
                    },
                  ],
                  110,
                )
              }
            />
            {sourceOpen && pages.length > 0 && (
              <div className="space-y-0.5 pb-1">
                {pages.map(([page, label]) => (
                  <TreeRow
                    key={page}
                    depth={1}
                    label={label}
                    active={
                      selection.kind === "registry" &&
                      selection.sourceId === source.id &&
                      selection.page === page
                    }
                    onClick={() => onSelect({ kind: "registry", sourceId: source.id, page })}
                  />
                ))}
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}

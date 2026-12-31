import type { ContextMenuItem } from "../Sidebar";
import { AddItemIcon } from "../AddIcons";
import type { ResourceAction, ResourceActionTarget, ResourceSelection } from "../resources";
import { TreeRow } from "./TreeRow";
import type { CloudNode } from "./types";

export function CloudTree({
  cloudNodes,
  searching,
  expanded,
  toggle,
  selection,
  onSelect,
  openMenu,
  onResourceAction,
}: {
  cloudNodes: CloudNode[];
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
      {/* Cloud accounts: level 1 account -> level 2 resource type -> level 3 item */}
      {cloudNodes.map(({ account, accountLabel, groups }) => {
        const accountNode = `cloud:${account.id}`;
        const accountOpen = searching ? true : expanded[accountNode] === true;
        const activeAccount =
          selection.kind === "cloud" &&
          selection.accountId === account.id &&
          selection.resourceType === null;
        return (
          <div key={account.id}>
            <TreeRow
              depth={0}
              label={accountLabel}
              title={`${accountLabel} · 右键编辑/测试连接/删除`}
              icon={<AddItemIcon itemKey={account.provider} size="xs" />}
              hasChildren
              expanded={accountOpen}
              active={activeAccount}
              onClick={() => {
                onSelect({
                  kind: "cloud",
                  accountId: account.id,
                  resourceType: null,
                  itemKey: null,
                });
                if (!searching) toggle(accountNode);
              }}
              onToggle={() => {
                if (!searching) toggle(accountNode);
              }}
              onContextMenu={(event) =>
                openMenu(
                  event,
                  [
                    {
                      label: "编辑账号",
                      onClick: () => onResourceAction("edit", { kind: "cloud", account }),
                    },
                    {
                      label: "测试连接",
                      onClick: () => onResourceAction("test", { kind: "cloud", account }),
                    },
                    {
                      label: "删除账号",
                      danger: true,
                      separatorBefore: true,
                      onClick: () => onResourceAction("delete", { kind: "cloud", account }),
                    },
                  ],
                  110,
                )
              }
            />
            {accountOpen && groups.length > 0 && (
              <div className="space-y-0.5 pb-1">
                {groups.map((group) => {
                  const typeNode = `${accountNode}:type:${group.type}`;
                  const typeOpen = searching ? true : expanded[typeNode] === true;
                  const activeType =
                    selection.kind === "cloud" &&
                    selection.accountId === account.id &&
                    selection.resourceType === group.type &&
                    selection.itemKey === null;
                  return (
                    <div key={group.type}>
                      <TreeRow
                        depth={1}
                        label={group.label}
                        count={group.count}
                        hasChildren
                        expanded={typeOpen}
                        active={activeType}
                        onClick={() => {
                          onSelect({
                            kind: "cloud",
                            accountId: account.id,
                            resourceType: group.type,
                            itemKey: null,
                          });
                          if (!searching) toggle(typeNode);
                        }}
                        onToggle={() => {
                          if (!searching) toggle(typeNode);
                        }}
                      />
                      {typeOpen &&
                        group.visibleItems.map((item) => {
                          const activeItem =
                            selection.kind === "cloud" &&
                            selection.accountId === account.id &&
                            selection.resourceType === group.type &&
                            selection.itemKey === item.key;
                          return (
                            <TreeRow
                              key={item.key}
                              depth={2}
                              label={item.label}
                              active={activeItem}
                              onClick={() =>
                                onSelect({
                                  kind: "cloud",
                                  accountId: account.id,
                                  resourceType: group.type,
                                  itemKey: item.key,
                                })
                              }
                            />
                          );
                        })}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}

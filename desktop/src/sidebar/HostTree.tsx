import type { Host } from "../workspace/types";
import type { ResourceSelection } from "../resources";
import { AddItemIcon } from "../AddIcons";
import { TreeRow } from "./TreeRow";

export function HostTree({
  showSsh,
  searching,
  sshOpen,
  visibleHosts,
  hosts,
  tabs,
  selection,
  activeHostId,
  selectedHostIds,
  onToggle,
  onSelectHostGroup,
  onRefreshHosts,
  onImportSsh,
  onClearHostSelection,
  onHostClick,
  onHostDoubleClick,
  onHostMouseDown,
  onHostContextMenu,
}: {
  showSsh: boolean;
  searching: boolean;
  sshOpen: boolean;
  visibleHosts: Host[];
  hosts: Host[];
  tabs: { host: Host }[];
  selection: ResourceSelection;
  activeHostId: string | null;
  selectedHostIds: string[];
  onToggle: () => void;
  onSelectHostGroup: () => void;
  onRefreshHosts: () => void;
  onImportSsh: () => void;
  onClearHostSelection: () => void;
  onHostClick: (event: React.MouseEvent, host: Host) => void;
  onHostDoubleClick: (event: React.MouseEvent, host: Host) => void;
  onHostMouseDown: (event: React.MouseEvent<HTMLLIElement>, index: number) => void;
  onHostContextMenu: (event: React.MouseEvent, host: Host) => void;
}) {
  return (
    <>
      {/* SSH */}
      {showSsh && (
        <>
          <TreeRow
            depth={0}
            label="SSH"
            icon={<AddItemIcon itemKey="host" size="xs" />}
            hasChildren
            expanded={sshOpen}
            count={searching ? visibleHosts.length : hosts.length}
            onClick={() => {
              onSelectHostGroup();
              onToggle();
            }}
            onToggle={() => {
              onToggle();
            }}
          />
          {sshOpen && (
            <div className="space-y-1.5 pb-1">
              {!searching && (
                <div className="flex items-center gap-1 pl-4">
                  <button
                    type="button"
                    onClick={onRefreshHosts}
                    className="rounded border border-ink-700 px-1.5 py-0.5 text-[10px] text-slate-400 hover:border-ink-600 hover:bg-ink-800 hover:text-slate-200"
                  >
                    刷新
                  </button>
                  <button
                    type="button"
                    onClick={onImportSsh}
                    className="rounded border border-ink-700 px-1.5 py-0.5 text-[10px] text-slate-400 hover:border-ink-600 hover:bg-ink-800 hover:text-slate-200"
                  >
                    导入 SSH 配置
                  </button>
                </div>
              )}
              {visibleHosts.length === 0 && !searching && (
                <div className="px-3 py-2 text-[11px] text-slate-500">
                  暂无主机，点击上方「添加资源」录入。
                </div>
              )}
              {selectedHostIds.length > 1 && !searching && (
                <div className="mx-1 flex items-center justify-between gap-2 rounded border border-sky-800/60 bg-sky-950/40 px-2 py-1 text-[11px] text-sky-200">
                  <span>已选中 {selectedHostIds.length} 台主机，右键可批量编辑</span>
                  <button
                    type="button"
                    onClick={onClearHostSelection}
                    className="shrink-0 text-slate-400 hover:text-slate-200"
                  >
                    取消
                  </button>
                </div>
              )}
              <ul className="space-y-1.5 pl-3 pr-1">
                {visibleHosts.map((host) => {
                  const index = hosts.indexOf(host);
                  const hostTabs = tabs.filter((tab) => tab.host.id === host.id);
                  const active = selection.kind === "host" && activeHostId === host.id;
                  const open = hostTabs.length > 0;
                  const multiSelected = selectedHostIds.includes(host.id);
                  return (
                    <li
                      key={host.id}
                      data-host-index={index}
                      onMouseDown={(event) => onHostMouseDown(event, index)}
                      onContextMenu={(event) => onHostContextMenu(event, host)}
                      className={`group rounded border px-2 py-1.5 text-xs ${
                        multiSelected
                          ? "border-sky-500 bg-sky-950/50 ring-1 ring-sky-500/40"
                          : active
                            ? "border-sky-500 bg-ink-800"
                            : "border-ink-700 bg-ink-900 hover:border-ink-600 hover:bg-ink-800/60"
                      }`}
                    >
                      <button
                        type="button"
                        className="w-full min-w-0 text-left"
                        onClick={(event) => onHostClick(event, host)}
                        onDoubleClick={(event) => onHostDoubleClick(event, host)}
                        title="单击切换已有会话，双击打开新会话；按住左键上下拖拽可多选，右键编辑/批量编辑/移除"
                      >
                        <div className="flex items-center gap-1.5 truncate font-medium text-slate-200">
                          {open && (
                            <span
                              className={`inline-block h-1.5 w-1.5 shrink-0 rounded-full ${
                                active ? "bg-emerald-400" : "bg-slate-500"
                              }`}
                            />
                          )}
                          <span className="truncate">{host.name}</span>
                          {open && hostTabs.length > 1 && (
                            <span className="ml-auto shrink-0 rounded bg-ink-700 px-1.5 py-0.5 text-[10px] font-normal text-slate-400">
                              {hostTabs.length} 个会话
                            </span>
                          )}
                        </div>
                        <div className="flex items-center gap-1.5 truncate text-[11px] text-slate-500">
                          <span className="truncate">
                            {host.username}@{host.address}:{host.port}
                          </span>
                          {host.managed_by === "cloud" && (
                            <span
                              className="shrink-0 rounded bg-emerald-950/70 px-1 py-0.5 text-[9px] text-emerald-300"
                              title={`云同步自动创建（${host.cloud_provider ?? "cloud"}），不可删除`}
                            >
                              云端自动
                            </span>
                          )}
                        </div>
                      </button>
                      {host.tags.length > 0 && (
                        <div className="mt-1 flex flex-wrap gap-1">
                          {host.tags.map((tag) => (
                            <span
                              key={tag}
                              className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] text-slate-400"
                            >
                              {tag}
                            </span>
                          ))}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
        </>
      )}
    </>
  );
}

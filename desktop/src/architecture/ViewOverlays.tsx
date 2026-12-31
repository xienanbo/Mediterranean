import {
  EDGE_COLOR,
  EDGE_LABEL,
  KIND_COLOR,
  KIND_LABEL,
  KIND_ORDER,
} from "./constants";

export function ArchitectureFilterPanel({
  collapsed,
  onToggleCollapsed,
  visibleNodeCount,
  accountFilter,
  accountOptions,
  onAccountChange,
  counts,
  hiddenKinds,
  onToggleKind,
  visibleEdgeKinds,
  collectedAt,
}: {
  collapsed: boolean;
  onToggleCollapsed: () => void;
  visibleNodeCount: number;
  accountFilter: string;
  accountOptions: [string, string][];
  onAccountChange: (value: string) => void;
  counts: Record<string, number>;
  hiddenKinds: Set<string>;
  onToggleKind: (kind: string) => void;
  visibleEdgeKinds: Set<string>;
  collectedAt: string | null;
}) {
  return (
    <div
      className={`absolute right-3 top-12 z-50 rounded-lg border border-ink-600 bg-ink-950/95 text-[11px] shadow-2xl backdrop-blur-sm transition-opacity ${
        collapsed ? "opacity-60" : "opacity-95"
      } hover:opacity-100 focus-within:opacity-100`}
    >
      <button
        type="button"
        onClick={onToggleCollapsed}
        className="flex items-center gap-2 px-2.5 py-1.5 text-left"
        title={collapsed ? "展开图例与筛选" : "折叠图例与筛选"}
      >
        <span className="font-medium text-slate-200">图例与筛选</span>
        <span className="text-[10px] text-slate-500">{visibleNodeCount} 节点</span>
        <span className="text-slate-400">{collapsed ? "▸" : "▾"}</span>
      </button>
      {!collapsed && (
        <div className="max-h-[60vh] w-[360px] space-y-2.5 overflow-y-auto border-t border-ink-700 p-2.5">
          <div className="flex items-center gap-1.5">
            <span className="shrink-0 text-[10px] text-slate-500">云账号</span>
            <select
              value={accountFilter}
              onChange={(event) => onAccountChange(event.target.value)}
              className="min-w-0 flex-1 rounded border border-ink-600 bg-ink-800 px-2 py-1 text-[11px] text-slate-200 outline-none focus:border-sky-500"
            >
              <option value="all">
                全部账号{accountOptions.length > 1 ? `（${accountOptions.length}）` : ""}
              </option>
              {accountOptions.map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </div>
          <div>
            <div className="mb-1 text-[10px] text-slate-500">
              类型筛选（点击显示/隐藏）
            </div>
            <div className="flex flex-wrap gap-1">
              {KIND_ORDER.filter((kind) => (counts[kind] ?? 0) > 0).map((kind) => {
                const hidden = hiddenKinds.has(kind);
                const color = KIND_COLOR[kind];
                return (
                  <button
                    key={kind}
                    onClick={() => onToggleKind(kind)}
                    className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] ${
                      hidden
                        ? "border-ink-700 text-slate-600 line-through"
                        : "border-ink-600 text-slate-300 hover:bg-ink-800"
                    }`}
                    title={hidden ? "点击显示" : "点击隐藏"}
                  >
                    <span
                      className="inline-block h-2 w-2 rounded-full"
                      style={{ backgroundColor: color?.stroke ?? "#94a3b8" }}
                    />
                    {KIND_LABEL[kind] ?? kind} ({counts[kind] ?? 0})
                  </button>
                );
              })}
            </div>
          </div>
          <div>
            <div className="mb-1 text-[10px] text-slate-500">连线图例</div>
            <div className="flex flex-wrap gap-x-3 gap-y-1 text-[10px] text-slate-500">
              {Array.from(visibleEdgeKinds).map((kind) => (
                <span key={kind} className="flex items-center gap-1">
                  <span
                    className="inline-block h-0.5 w-5"
                    style={{ backgroundColor: EDGE_COLOR[kind] ?? "#64748b" }}
                  />
                  {EDGE_LABEL[kind] ?? kind}
                  {kind === "service_call" || kind === "tool_traffic"
                    ? "（动画=实时流量）"
                    : ""}
                </span>
              ))}
              {visibleEdgeKinds.size === 0 && (
                <span className="text-slate-600">
                  关联关系通过区域/VPC 容器、卡片挂载片与角标呈现；实时流量需可达 SSH 主机采集
                </span>
              )}
            </div>
          </div>
          <div className="text-[10px] text-slate-600">
            单页纵向流向 · 滚轮上下滚动 · Ctrl+滚轮缩放（放大以鼠标为中心，缩小保持居中）·「适配」随窗口自动宽度
            {collectedAt && (
              <span className="ml-1 text-slate-500">
                · 采集于 {new Date(collectedAt).toLocaleTimeString()}
              </span>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export function ArchitectureViewControls({
  zoom,
  zoomActive,
  fullscreen,
  onStepZoom,
  onResetZoom,
  onFitWidth,
  onToggleFullscreen,
}: {
  zoom: number;
  zoomActive: boolean;
  fullscreen: boolean;
  onStepZoom: (delta: number) => void;
  onResetZoom: () => void;
  onFitWidth: () => void;
  onToggleFullscreen: () => void;
}) {
  return (
    <div
      className={`absolute bottom-3 left-3 z-30 flex items-center gap-1 rounded-lg border border-ink-600 bg-ink-950/95 px-1.5 py-1 text-xs shadow-2xl backdrop-blur-sm transition-opacity ${
        zoomActive ? "opacity-100" : "opacity-50"
      } hover:opacity-100 focus-within:opacity-100`}
      title="Ctrl+滚轮缩放：放大以当前鼠标焦点为中心，缩小保持居中"
    >
      <button
        className="px-1.5 text-slate-300 hover:text-sky-300"
        onClick={() => onStepZoom(-0.1)}
        title="缩小（保持居中）"
      >
        −
      </button>
      <span className="w-10 text-center font-mono text-[10px] text-slate-400">
        {Math.round(zoom * 100)}%
      </span>
      <button
        className="px-1.5 text-slate-300 hover:text-sky-300"
        onClick={() => onStepZoom(0.1)}
        title="放大"
      >
        +
      </button>
      <button
        className="border-l border-ink-700 pl-1.5 text-[10px] text-slate-400 hover:text-sky-300"
        onClick={onResetZoom}
        title="回到适配大小（100%）"
      >
        100%
      </button>
      <button
        className="pl-1 text-[10px] text-slate-400 hover:text-sky-300"
        onClick={onFitWidth}
        title="适配窗口宽度（设为 100%）"
      >
        适配
      </button>
      <span className="mx-1 h-3 w-px bg-ink-700" />
      <button
        className="px-1 text-[10px] text-slate-300 hover:text-sky-300"
        onClick={onToggleFullscreen}
        title={fullscreen ? "退出全屏（Esc）" : "全屏查看整体架构"}
      >
        {fullscreen ? "退出全屏" : "全屏"}
      </button>
    </div>
  );
}

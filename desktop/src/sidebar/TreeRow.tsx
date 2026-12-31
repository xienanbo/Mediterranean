export function TreeRow({
  depth,
  label,
  active = false,
  hasChildren = false,
  expanded = false,
  count,
  title,
  icon,
  onClick,
  onToggle,
  onContextMenu,
}: {
  depth: number;
  label: string;
  active?: boolean;
  hasChildren?: boolean;
  expanded?: boolean;
  count?: number;
  title?: string;
  icon?: React.ReactNode;
  onClick: () => void;
  /** Toggles expand/collapse only; does not change the right-side selection. */
  onToggle?: () => void;
  onContextMenu?: (event: React.MouseEvent) => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      onContextMenu={onContextMenu}
      title={title}
      className={`flex w-full items-center gap-1.5 rounded px-2 py-1.5 text-left text-xs transition-colors ${
        active ? "bg-ink-700 text-sky-300" : "text-slate-300 hover:bg-ink-800"
      }`}
      style={{ paddingLeft: 2 + depth * 14 }}
    >
      {hasChildren ? (
        <span
          role="button"
          tabIndex={-1}
          title={expanded ? "收起" : "展开"}
          onClick={(event) => {
            event.stopPropagation();
            onToggle?.();
          }}
          className={`flex h-4 w-4 shrink-0 items-center justify-center rounded text-[8px] text-slate-500 transition-transform hover:bg-ink-700 hover:text-slate-200 ${
            expanded ? "rotate-90" : ""
          }`}
        >
          ▶
        </span>
      ) : (
        <span className="h-4 w-4 shrink-0" />
      )}
      {icon ?? <span className="h-5 w-5 shrink-0" />}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && <span className="shrink-0 text-[10px] text-slate-500">{count}</span>}
    </button>
  );
}

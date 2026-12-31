import { useCallback, useEffect, useRef, useState } from "react";

/**
 * Shared left-sidebar primitives used by every "connection/instance list"
 * page (hosts, cloud accounts, registry sources). Adding a sidebar capability
 * here keeps all three pages consistent.
 */

export const SIDEBAR_MIN_WIDTH = 200;
export const SIDEBAR_MAX_WIDTH = 480;
export const SIDEBAR_MAIN_MIN_WIDTH = 320;

function readStoredWidth(storageKey: string, fallback: number): number {
  try {
    const raw = window.localStorage.getItem(storageKey);
    if (raw) {
      const value = Number(raw);
      if (Number.isFinite(value)) {
        return Math.min(SIDEBAR_MAX_WIDTH, Math.max(SIDEBAR_MIN_WIDTH, value));
      }
    }
  } catch {
    /* ignore storage errors */
  }
  return fallback;
}

/**
 * Persisted drag-to-resize width for a left sidebar.
 * `reserveRight` is the width of any right-side panel that must stay visible.
 */
export function useResizableSidebar(
  storageKey: string,
  fallback: number,
  reserveRight = 0,
): { width: number; startResize: (event: React.MouseEvent) => void } {
  const [width, setWidth] = useState(() => readStoredWidth(storageKey, fallback));
  const reserveRightRef = useRef(reserveRight);
  reserveRightRef.current = reserveRight;

  useEffect(() => {
    try {
      window.localStorage.setItem(storageKey, String(width));
    } catch {
      /* ignore storage errors */
    }
  }, [storageKey, width]);

  const startResize = useCallback(
    (event: React.MouseEvent) => {
      event.preventDefault();
      const startX = event.clientX;
      const startWidth = width;
      const reserved = reserveRightRef.current;
      document.body.style.cursor = "col-resize";
      document.body.style.userSelect = "none";
      const onMove = (moveEvent: MouseEvent) => {
        const delta = moveEvent.clientX - startX;
        const maxAllowed = Math.min(
          SIDEBAR_MAX_WIDTH,
          Math.max(
            SIDEBAR_MIN_WIDTH,
            window.innerWidth - reserved - SIDEBAR_MAIN_MIN_WIDTH,
          ),
        );
        setWidth(Math.min(maxAllowed, Math.max(SIDEBAR_MIN_WIDTH, startWidth + delta)));
      };
      const onUp = () => {
        document.body.style.cursor = "";
        document.body.style.userSelect = "";
        window.removeEventListener("mousemove", onMove);
        window.removeEventListener("mouseup", onUp);
      };
      window.addEventListener("mousemove", onMove);
      window.addEventListener("mouseup", onUp);
    },
    [width],
  );

  return { width, startResize };
}

/** Sidebar chrome + drag handle shared by all left-sidebar views. */
export function SidebarPanel({
  title,
  width,
  actions,
  header,
  scroll = true,
  contentClassName = "",
  onResizeStart,
  resizerTitle = "拖动调整左侧栏宽度",
  children,
}: {
  title?: string;
  width: number;
  actions?: React.ReactNode;
  header?: React.ReactNode;
  scroll?: boolean;
  contentClassName?: string;
  onResizeStart: (event: React.MouseEvent) => void;
  resizerTitle?: string;
  children: React.ReactNode;
}) {
  return (
    <>
      <aside
        className="flex shrink-0 flex-col border-r border-ink-700 bg-ink-900"
        style={{ width }}
      >
        {header ?? (
          <div className="flex items-center justify-between px-3 py-2 text-sm">
            <span className="font-medium text-slate-300">{title}</span>
            <div className="flex items-center gap-1.5">{actions}</div>
          </div>
        )}
        {scroll ? (
          <div
            className={`min-h-0 flex-1 overflow-y-auto px-3 pb-3 text-xs ${contentClassName}`}
          >
            {children}
          </div>
        ) : (
          <div
            className={`flex min-h-0 flex-1 flex-col text-xs ${contentClassName}`}
          >
            {children}
          </div>
        )}
      </aside>
      <div
        role="separator"
        aria-orientation="vertical"
        title={resizerTitle}
        onMouseDown={onResizeStart}
        className="w-1 shrink-0 cursor-col-resize bg-ink-800/80 transition-colors hover:bg-sky-500/70 active:bg-sky-500"
      />
    </>
  );
}

/** Floating dialog shared by add/edit forms; no backdrop, draggable by its header. */
export function Modal({
  title,
  onClose,
  widthClass = "max-w-lg",
  children,
}: {
  title: string;
  onClose: () => void;
  widthClass?: string;
  children: React.ReactNode;
}) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const [position, setPosition] = useState<{ x: number; y: number } | null>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  function startDrag(event: React.MouseEvent) {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest("button")) return;
    const dialog = dialogRef.current;
    if (!dialog) return;
    event.preventDefault();
    const rect = dialog.getBoundingClientRect();
    const startX = event.clientX;
    const startY = event.clientY;
    const origX = rect.left;
    const origY = rect.top;
    const width = rect.width;
    document.body.style.cursor = "move";
    document.body.style.userSelect = "none";
    const onMove = (moveEvent: MouseEvent) => {
      const nextX = Math.min(
        window.innerWidth - 80,
        Math.max(80 - width, origX + moveEvent.clientX - startX),
      );
      const nextY = Math.min(
        window.innerHeight - 40,
        Math.max(0, origY + moveEvent.clientY - startY),
      );
      setPosition({ x: nextX, y: nextY });
    };
    const onUp = () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  return (
    <div
      ref={dialogRef}
      role="dialog"
      aria-modal="false"
      style={
        position
          ? { left: position.x, top: position.y }
          : { left: "50%", top: "50%", transform: "translate(-50%, -50%)" }
      }
      className={`fixed z-50 max-h-[90vh] w-full ${widthClass} overflow-y-auto rounded-xl border border-ink-600 bg-ink-900 shadow-2xl`}
      onContextMenu={(event) => event.preventDefault()}
    >
      <div
        onMouseDown={startDrag}
        title="拖动标题栏移动窗口"
        className="flex cursor-move select-none items-center justify-between border-b border-ink-700 px-5 py-3"
      >
        <div className="text-sm font-medium text-sky-400">{title}</div>
        <button
          type="button"
          onClick={onClose}
          className="cursor-pointer text-slate-400 hover:text-slate-200"
          title="关闭（Esc）"
        >
          ✕
        </button>
      </div>
      <div className="p-4">{children}</div>
    </div>
  );
}

export interface ContextMenuItem {
  label: string;
  onClick: () => void;
  danger?: boolean;
  separatorBefore?: boolean;
}

/** Clamp a right-click position so the menu stays inside the window. */
export function contextMenuPosition(
  event: React.MouseEvent,
  estimatedHeight: number,
  width = 176,
): { x: number; y: number } {
  return {
    x: Math.min(event.clientX, Math.max(8, window.innerWidth - width - 8)),
    y: Math.min(event.clientY, Math.max(8, window.innerHeight - estimatedHeight - 8)),
  };
}

export function ContextMenu({
  x,
  y,
  items,
  onClose,
}: {
  x: number;
  y: number;
  items: ContextMenuItem[];
  onClose: () => void;
}) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const close = () => onCloseRef.current();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  return (
    <div
      className="fixed z-[60] w-44 overflow-hidden rounded-lg border border-ink-600 bg-ink-900 py-1 text-xs shadow-2xl"
      style={{ left: x, top: y }}
      onMouseDown={(event) => event.stopPropagation()}
      onContextMenu={(event) => event.preventDefault()}
    >
      {items.map((item) => (
        <div key={item.label}>
          {item.separatorBefore && <div className="my-1 border-t border-ink-700" />}
          <button
            className={`flex w-full items-center px-3 py-1.5 text-left ${
              item.danger
                ? "text-rose-400 hover:bg-rose-950/40"
                : "text-slate-300 hover:bg-ink-800"
            }`}
            onClick={() => {
              onClose();
              item.onClick();
            }}
          >
            {item.label}
          </button>
        </div>
      ))}
    </div>
  );
}

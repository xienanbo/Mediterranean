import { useEffect, useRef, useState } from "react";
import { contextMenuPosition } from "../Sidebar";
import type { ResourceSelection } from "../resources";
import type { Host } from "./types";

export interface HostContextMenu {
  host: Host;
  x: number;
  y: number;
  multi: boolean;
}

/** Host list selection: click/double-click, drag multi-select, context menu. */
export function useHostSelection({
  hosts,
  selection: _selection,
  setSelection,
  openHost,
  createSession,
}: {
  hosts: Host[];
  selection: ResourceSelection;
  setSelection: (selection: ResourceSelection) => void;
  openHost: (host: Host) => void;
  createSession: (host: Host) => void;
}) {
  const [selectedHostIds, setSelectedHostIds] = useState<string[]>([]);
  const [showBatchEdit, setShowBatchEdit] = useState(false);
  const [contextMenu, setContextMenu] = useState<HostContextMenu | null>(null);
  const hostClickTimer = useRef<number | null>(null);
  const suppressHostClickRef = useRef(false);

  const selectedHosts = hosts.filter((host) => selectedHostIds.includes(host.id));

  useEffect(() => {
    if (showBatchEdit && selectedHosts.length <= 1) {
      setShowBatchEdit(false);
    }
  }, [showBatchEdit, selectedHosts.length]);

  function queueHostClick(host: Host) {
    if (hostClickTimer.current !== null) {
      window.clearTimeout(hostClickTimer.current);
      hostClickTimer.current = null;
    }
    hostClickTimer.current = window.setTimeout(() => {
      hostClickTimer.current = null;
      openHost(host);
    }, 300);
  }

  function cancelQueuedHostClick() {
    if (hostClickTimer.current !== null) {
      window.clearTimeout(hostClickTimer.current);
      hostClickTimer.current = null;
    }
  }

  function handleSidebarHostClick(event: React.MouseEvent, host: Host) {
    if (suppressHostClickRef.current) {
      suppressHostClickRef.current = false;
      event.preventDefault();
      return;
    }
    if (event.detail === 1) {
      setSelectedHostIds([]);
      setSelection({ kind: "host" });
      queueHostClick(host);
    } else {
      cancelQueuedHostClick();
    }
  }

  function handleSidebarHostDoubleClick(event: React.MouseEvent, host: Host) {
    if (suppressHostClickRef.current) {
      suppressHostClickRef.current = false;
      event.preventDefault();
      return;
    }
    event.preventDefault();
    setSelectedHostIds([]);
    cancelQueuedHostClick();
    setSelection({ kind: "host" });
    createSession(host);
  }

  function handleSidebarHostContextMenu(event: React.MouseEvent, host: Host) {
    event.preventDefault();
    const multi = selectedHostIds.length > 1 && selectedHostIds.includes(host.id);
    if (!multi && selectedHostIds.length > 0) {
      setSelectedHostIds([]);
    }
    setContextMenu({
      host,
      multi,
      ...contextMenuPosition(event, multi ? 164 : 132),
    });
  }

  function startHostDragSelect(event: React.MouseEvent<HTMLLIElement>, anchorIndex: number) {
    if (event.button !== 0) return;
    const startX = event.clientX;
    const startY = event.clientY;
    const scroller = event.currentTarget.closest(".overflow-y-auto") as HTMLElement | null;
    let moved = false;
    let lastX = startX;
    let lastY = startY;
    let latestIds: string[] = [];
    let rafId = 0;

    const indexAtPoint = (x: number, y: number): number | null => {
      const el = document.elementFromPoint(x, y);
      const li = el?.closest("[data-host-index]") as HTMLElement | null;
      if (!li) return null;
      const parsed = Number(li.dataset.hostIndex);
      return Number.isInteger(parsed) ? parsed : null;
    };

    const updateSelectionAt = (x: number, y: number) => {
      const current = indexAtPoint(x, y);
      if (current === null) return;
      const start = Math.min(anchorIndex, current);
      const end = Math.max(anchorIndex, current);
      latestIds = hosts.slice(start, end + 1).map((host) => host.id);
      setSelectedHostIds(latestIds);
    };

    const tick = () => {
      if (!moved) {
        rafId = window.requestAnimationFrame(tick);
        return;
      }
      if (scroller) {
        const rect = scroller.getBoundingClientRect();
        let delta = 0;
        if (lastY < rect.top + 28) delta = -10;
        else if (lastY > rect.bottom - 28) delta = 10;
        if (delta !== 0) {
          const before = scroller.scrollTop;
          scroller.scrollTop += delta;
          if (scroller.scrollTop !== before) updateSelectionAt(lastX, lastY);
        }
      }
      rafId = window.requestAnimationFrame(tick);
    };

    const onMove = (moveEvent: MouseEvent) => {
      lastX = moveEvent.clientX;
      lastY = moveEvent.clientY;
      if (
        !moved &&
        Math.abs(moveEvent.clientX - startX) < 4 &&
        Math.abs(moveEvent.clientY - startY) < 4
      ) {
        return;
      }
      if (!moved) {
        moved = true;
        document.body.style.userSelect = "none";
        window.getSelection()?.removeAllRanges();
      }
      updateSelectionAt(moveEvent.clientX, moveEvent.clientY);
    };

    const onUp = () => {
      window.cancelAnimationFrame(rafId);
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (moved) {
        suppressHostClickRef.current = true;
        window.setTimeout(() => {
          suppressHostClickRef.current = false;
        }, 0);
        if (latestIds.length <= 1) setSelectedHostIds([]);
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    rafId = window.requestAnimationFrame(tick);
  }

  return {
    selectedHostIds,
    setSelectedHostIds,
    selectedHosts,
    showBatchEdit,
    setShowBatchEdit,
    contextMenu,
    setContextMenu,
    handleSidebarHostClick,
    handleSidebarHostDoubleClick,
    handleSidebarHostContextMenu,
    startHostDragSelect,
  };
}

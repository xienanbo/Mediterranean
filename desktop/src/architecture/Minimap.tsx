import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { LayoutResult } from "./layout";

// ---------------------------------------------------------------------------
// Main view
// ---------------------------------------------------------------------------

export interface MinimapNode {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
}

/** Scroll-synced minimap; keeps its viewport state local so scrolling does
 * not re-render the heavy architecture canvas. */
export const ArchitectureMinimap = memo(function ArchitectureMinimap({
  layout,
  placedNodes,
  zoom,
  zoomPercent,
  scrollRef,
}: {
  layout: LayoutResult;
  placedNodes: MinimapNode[];
  /** Raw effective scale used for geometry/scroll math. */
  zoom: number;
  /** Relative zoom shown to the user (1 = fit-width baseline = 100%). */
  zoomPercent: number;
  scrollRef: React.MutableRefObject<HTMLDivElement | null>;
}) {
  const MINIMAP_W = 240;
  const MINIMAP_H = 160;
  const minimapRef = useRef<HTMLDivElement | null>(null);
  const [collapsed, setCollapsed] = useState(() => {
    try {
      return window.localStorage.getItem("mediterranean.arch.minimapCollapsed") === "1";
    } catch {
      return false;
    }
  });
  const [view, setView] = useState({ left: 0, top: 0, width: 0, height: 0 });

  function toggleCollapsed() {
    setCollapsed((value) => {
      const next = !value;
      try {
        window.localStorage.setItem("mediterranean.arch.minimapCollapsed", next ? "1" : "0");
      } catch {
        /* ignore storage errors */
      }
      return next;
    });
  }
  const mmScale = Math.min((MINIMAP_W - 8) / layout.width, (MINIMAP_H - 8) / layout.height);
  const mmOffX = (MINIMAP_W - layout.width * mmScale) / 2;
  const mmOffY = (MINIMAP_H - layout.height * mmScale) / 2;

  useEffect(() => {
    if (collapsed) return;
    const el = scrollRef.current;
    if (!el) return;
    let raf = 0;
    const update = () => {
      raf = 0;
      setView({
        left: el.scrollLeft,
        top: el.scrollTop,
        width: el.clientWidth,
        height: el.clientHeight,
      });
    };
    const schedule = () => {
      if (!raf) raf = requestAnimationFrame(update);
    };
    update();
    el.addEventListener("scroll", schedule, { passive: true });
    const observer = new ResizeObserver(schedule);
    observer.observe(el);
    return () => {
      if (raf) cancelAnimationFrame(raf);
      el.removeEventListener("scroll", schedule);
      observer.disconnect();
    };
  }, [scrollRef, zoom, layout, collapsed]);

  function dragMinimap(event: React.PointerEvent<HTMLDivElement>) {
    const map = minimapRef.current;
    if (!map) return;
    event.preventDefault();
    const mapRect = map.getBoundingClientRect();
    const centerOn = (clientX: number, clientY: number) => {
      const el = scrollRef.current;
      if (!el) return;
      const logicalX = (clientX - mapRect.left - mmOffX) / mmScale;
      const logicalY = (clientY - mapRect.top - mmOffY) / mmScale;
      el.scrollLeft = Math.max(0, logicalX * zoom - el.clientWidth / 2);
      el.scrollTop = Math.max(0, logicalY * zoom - el.clientHeight / 2);
      setView({
        left: el.scrollLeft,
        top: el.scrollTop,
        width: el.clientWidth,
        height: el.clientHeight,
      });
    };
    centerOn(event.clientX, event.clientY);
    const move = (ev: PointerEvent) => centerOn(ev.clientX, ev.clientY);
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  const staticLayer = useMemo(
    () => (
      <>
        {layout.panels.map((panel, index) => (
          <rect
            key={`mp-p-${index}`}
            x={mmOffX + panel.x * mmScale}
            y={mmOffY + panel.y * mmScale}
            width={Math.max(1, panel.w * mmScale)}
            height={Math.max(1, panel.h * mmScale)}
            fill={
              panel.tone === "region"
                ? "#111827"
                : panel.tone === "ingress"
                  ? "#0c2a3a"
                  : panel.tone === "vpc" || panel.tone === "subnet"
                    ? "#0d2b2a"
                    : panel.tone === "registry"
                      ? "#221735"
                      : panel.tone === "hosts"
                        ? "#102a22"
                        : "#1a2430"
            }
            stroke="#334155"
            strokeWidth={0.5}
          />
        ))}
        {layout.emptyVpcs.map((box) => (
          <rect
            key={`mp-e-${box.vpc.id}`}
            x={mmOffX + box.x * mmScale}
            y={mmOffY + box.y * mmScale}
            width={Math.max(1, box.w * mmScale)}
            height={Math.max(1, box.h * mmScale)}
            fill="#0f2f2d"
            stroke="#2dd4bf"
            strokeOpacity={0.4}
            strokeWidth={0.5}
          />
        ))}
        {layout.secondary.map((box) => (
          <rect
            key={`mp-s-${box.region}`}
            x={mmOffX + box.x * mmScale}
            y={mmOffY + box.y * mmScale}
            width={Math.max(1, box.w * mmScale)}
            height={Math.max(1, box.h * mmScale)}
            fill="#17202b"
            stroke="#475569"
            strokeWidth={0.5}
          />
        ))}
        {placedNodes.map((node) => (
          <rect
            key={`mp-n-${node.id}`}
            x={mmOffX + node.x * mmScale}
            y={mmOffY + node.y * mmScale}
            width={Math.max(1.5, node.w * mmScale)}
            height={Math.max(1.2, node.h * mmScale)}
            fill={node.color}
            opacity={0.78}
          />
        ))}
      </>
    ),
    [layout, placedNodes, mmScale, mmOffX, mmOffY],
  );

  return (
    <div
      className={`absolute bottom-3 right-3 z-30 rounded-lg border border-ink-600 bg-ink-950/90 p-1 shadow-2xl backdrop-blur-sm transition-opacity duration-150 hover:opacity-100 focus-within:opacity-100 ${
        collapsed ? "opacity-50" : "opacity-60"
      }`}
    >
      <div className="flex items-center justify-between gap-2 px-1 text-[9px] text-slate-500">
        <button
          type="button"
          onClick={toggleCollapsed}
          className="flex items-center gap-1 text-slate-300 hover:text-sky-300"
          title={collapsed ? "展开概览" : "折叠概览"}
        >
          <span>概览</span>
          <span>{collapsed ? "▸" : "▾"}</span>
        </button>
        <span className="font-mono">{Math.round(zoomPercent * 100)}%</span>
      </div>
      {!collapsed && (
        <div
          ref={minimapRef}
          onPointerDown={dragMinimap}
          className="cursor-crosshair touch-none select-none"
          style={{ width: MINIMAP_W, height: MINIMAP_H }}
        >
          <svg width={MINIMAP_W} height={MINIMAP_H} className="block rounded bg-ink-950">
            <rect width={MINIMAP_W} height={MINIMAP_H} fill="#0b0f14" />
            {staticLayer}
            <rect
              x={mmOffX + (view.left / zoom) * mmScale}
              y={mmOffY + (view.top / zoom) * mmScale}
              width={Math.max(14, (view.width / zoom) * mmScale)}
              height={Math.max(10, (view.height / zoom) * mmScale)}
              fill="rgba(248,250,252,0.12)"
              stroke="#f8fafc"
              strokeWidth={1.2}
            />
          </svg>
        </div>
      )}
    </div>
  );
});

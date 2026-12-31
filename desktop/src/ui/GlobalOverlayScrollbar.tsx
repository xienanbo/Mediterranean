import { useCallback, useEffect, useRef, useState } from "react";

interface ScrollMetrics {
  max: number;
  thumb: number;
  pos: number;
}

interface ScrollInfo {
  el: HTMLElement;
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
  vertical: ScrollMetrics | null;
  horizontal: ScrollMetrics | null;
  visible: boolean;
  nearEdge: boolean;
  dragging: boolean;
}

const STRIP = 10;
const MIN_THUMB = 24;

function isScrollable(el: HTMLElement, axis: "y" | "x"): boolean {
  const style = window.getComputedStyle(el);
  if (axis === "y") {
    if (el.scrollHeight <= el.clientHeight + 1) return false;
    return /(auto|scroll|overlay)/.test(style.overflowY);
  }
  if (el.scrollWidth <= el.clientWidth + 1) return false;
  return /(auto|scroll|overlay)/.test(style.overflowX);
}

function measure(el: HTMLElement): Omit<ScrollInfo, "el" | "visible" | "nearEdge" | "dragging"> {
  const rect = el.getBoundingClientRect();
  const maxY = Math.max(0, el.scrollHeight - el.clientHeight);
  const maxX = Math.max(0, el.scrollWidth - el.clientWidth);
  const vertical =
    maxY > 1 && isScrollable(el, "y")
      ? {
          max: maxY,
          thumb: Math.max(
            MIN_THUMB,
            Math.min(rect.height, (el.clientHeight / el.scrollHeight) * rect.height),
          ),
          pos: el.scrollTop,
        }
      : null;
  const horizontal =
    maxX > 1 && isScrollable(el, "x")
      ? {
          max: maxX,
          thumb: Math.max(
            MIN_THUMB,
            Math.min(rect.width, (el.clientWidth / el.scrollWidth) * rect.width),
          ),
          pos: el.scrollLeft,
        }
      : null;
  return {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
    width: rect.width,
    height: rect.height,
    vertical,
    horizontal,
  };
}

function findScrollHostAt(target: EventTarget | null, x: number, y: number): HTMLElement | null {
  let el: HTMLElement | null = target instanceof HTMLElement ? target : null;
  for (let depth = 0; el && depth < 16; depth += 1, el = el.parentElement) {
    if (el === document.body || el === document.documentElement) continue;
    if (el.clientWidth === 0 || el.clientHeight === 0) continue;
    const rect = el.getBoundingClientRect();
    if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) continue;
    const nearRight = rect.right - x <= STRIP && isScrollable(el, "y");
    const nearBottom = rect.bottom - y <= STRIP && isScrollable(el, "x");
    if (nearRight || nearBottom) return el;
  }
  return null;
}

/**
 * App-wide overlay scrollbars. Native scrollbars are hidden in CSS (so they
 * never reserve layout space); this component shows the same thin, fading
 * thumb used by the workspace sidebar for every scroll container.
 */
export function GlobalOverlayScrollbar() {
  const [info, setInfo] = useState<ScrollInfo | null>(null);
  const infoRef = useRef<ScrollInfo | null>(null);
  const hideTimer = useRef<number | null>(null);
  const scrollTimer = useRef<number | null>(null);
  const hoveringStrip = useRef(false);
  const draggingRef = useRef(false);

  const commit = useCallback((next: ScrollInfo | null) => {
    infoRef.current = next;
    setInfo(next);
  }, []);

  const clearHideTimer = useCallback(() => {
    if (hideTimer.current !== null) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  }, []);

  const showFor = useCallback(
    (
      el: HTMLElement,
      overrides: Partial<Pick<ScrollInfo, "visible" | "nearEdge" | "dragging">> = {},
    ) => {
      const previous = infoRef.current;
      const measured = measure(el);
      if (!measured.vertical && !measured.horizontal) {
        commit(null);
        return;
      }
      clearHideTimer();
      const keep = previous && previous.el === el ? previous : null;
      commit({
        ...measured,
        el,
        visible: overrides.visible ?? keep?.visible ?? true,
        nearEdge: overrides.nearEdge ?? keep?.nearEdge ?? false,
        dragging: overrides.dragging ?? keep?.dragging ?? false,
      });
    },
    [clearHideTimer, commit],
  );

  const scheduleHide = useCallback(() => {
    clearHideTimer();
    hideTimer.current = window.setTimeout(() => {
      hideTimer.current = null;
      if (draggingRef.current || hoveringStrip.current) return;
      const current = infoRef.current;
      if (!current) return;
      commit({ ...current, visible: false });
    }, 900);
  }, [clearHideTimer, commit]);

  useEffect(() => {
    const onScroll = (event: Event) => {
      const target = event.target;
      if (!(target instanceof HTMLElement)) return;
      if (target === document.documentElement || target === document.body) return;
      scrolling = true;
      const current = infoRef.current;
      if (current && current.el === target) {
        showFor(target, { visible: true });
      } else {
        showFor(target, { visible: true, nearEdge: false, dragging: false });
      }
      scheduleHide();
      if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current);
      scrollTimer.current = window.setTimeout(() => {
        scrollTimer.current = null;
        scrolling = false;
      }, 1000);
    };
    let scrolling = false;
    let raf = 0;
    let lastX = 0;
    let lastY = 0;
    let lastTarget: EventTarget | null = null;

    const onPointerMove = (event: PointerEvent) => {
      if (draggingRef.current) return;
      lastX = event.clientX;
      lastY = event.clientY;
      lastTarget = event.target;
      if (raf) return;
      raf = window.requestAnimationFrame(() => {
        raf = 0;
        if (lastTarget instanceof Element && lastTarget.closest("[data-overlay-scrollbar]")) {
          const current = infoRef.current;
          if (current) {
            hoveringStrip.current = true;
            showFor(current.el, { visible: true, nearEdge: true });
          }
          return;
        }
        const host = findScrollHostAt(lastTarget, lastX, lastY);
        if (host) {
          hoveringStrip.current = true;
          showFor(host, { visible: true, nearEdge: true });
          return;
        }
        hoveringStrip.current = false;
        const current = infoRef.current;
        if (!current) return;
        if (scrolling || current.dragging) {
          if (current.nearEdge) commit({ ...current, nearEdge: false });
          return;
        }
        const measured = measure(current.el);
        if (!measured.vertical && !measured.horizontal) {
          commit(null);
        } else {
          commit({ ...current, ...measured, visible: false, nearEdge: false });
        }
      });
    };

    const onResize = () => {
      const current = infoRef.current;
      if (!current) return;
      const measured = measure(current.el);
      if (!measured.vertical && !measured.horizontal) {
        commit(null);
      } else {
        commit({ ...current, ...measured });
      }
    };

    document.addEventListener("scroll", onScroll, true);
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("resize", onResize);
    return () => {
      document.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("resize", onResize);
      if (raf) window.cancelAnimationFrame(raf);
      clearHideTimer();
      if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current);
    };
  }, [clearHideTimer, commit, scheduleHide, showFor]);

  const startDrag = useCallback(
    (axis: "vertical" | "horizontal", event: React.PointerEvent) => {
      const current = infoRef.current;
      if (!current || event.button !== 0) return;
      event.preventDefault();
      event.stopPropagation();
      const el = current.el;
      const metrics = axis === "vertical" ? current.vertical : current.horizontal;
      if (!metrics) return;
      draggingRef.current = true;
      clearHideTimer();
      commit({ ...current, visible: true, nearEdge: true, dragging: true });
      const rect = el.getBoundingClientRect();
      const track = axis === "vertical" ? rect.height : rect.width;
      const movable = Math.max(1, track - metrics.thumb);
      const ratio = metrics.max / movable;
      const startPointer = axis === "vertical" ? event.clientY : event.clientX;
      const startScroll = axis === "vertical" ? el.scrollTop : el.scrollLeft;
      const onMove = (moveEvent: PointerEvent) => {
        const delta = (axis === "vertical" ? moveEvent.clientY : moveEvent.clientX) - startPointer;
        if (axis === "vertical") {
          el.scrollTop = startScroll + delta * ratio;
        } else {
          el.scrollLeft = startScroll + delta * ratio;
        }
      };
      const onUp = () => {
        draggingRef.current = false;
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        const latest = infoRef.current;
        if (latest) commit({ ...latest, dragging: false });
        scheduleHide();
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    },
    [clearHideTimer, commit, scheduleHide],
  );

  if (!info) return null;
  const { vertical, horizontal, visible } = info;

  const renderVertical = () => {
    if (!vertical) return null;
    const maxThumbTop = Math.max(0, info.height - vertical.thumb);
    const thumbTop =
      vertical.max > 0 ? Math.min(maxThumbTop, (vertical.pos / vertical.max) * maxThumbTop) : 0;
    return (
      <div
        className="pointer-events-none fixed z-[200] w-2.5"
        style={{ left: info.right - STRIP, top: info.top, height: info.height }}
      >
        <div
          className={`absolute inset-y-0 right-0 w-1.5 rounded-full transition-colors ${
            visible ? "bg-slate-500/20" : "bg-transparent"
          }`}
        />
        <div
          data-overlay-scrollbar
          role="scrollbar"
          aria-orientation="vertical"
          aria-valuemin={0}
          aria-valuemax={vertical.max}
          aria-valuenow={Math.round(vertical.pos)}
          onPointerDown={(event) => startDrag("vertical", event)}
          className={`group absolute right-0 w-1.5 rounded-full bg-slate-300/45 transition-colors hover:bg-slate-200/80 ${
            visible ? "pointer-events-auto" : "pointer-events-none"
          } ${info.dragging ? "cursor-grabbing bg-slate-200/80" : "cursor-grab"}`}
          style={{ height: vertical.thumb, transform: `translateY(${thumbTop}px)` }}
        />
      </div>
    );
  };

  const renderHorizontal = () => {
    if (!horizontal) return null;
    const maxThumbLeft = Math.max(0, info.width - horizontal.thumb);
    const thumbLeft =
      horizontal.max > 0
        ? Math.min(maxThumbLeft, (horizontal.pos / horizontal.max) * maxThumbLeft)
        : 0;
    return (
      <div
        className="pointer-events-none fixed z-[200] h-2.5"
        style={{ left: info.left, top: info.bottom - STRIP, width: info.width }}
      >
        <div
          className={`absolute inset-x-0 bottom-0 h-1.5 rounded-full transition-colors ${
            visible ? "bg-slate-500/20" : "bg-transparent"
          }`}
        />
        <div
          data-overlay-scrollbar
          role="scrollbar"
          aria-orientation="horizontal"
          aria-valuemin={0}
          aria-valuemax={horizontal.max}
          aria-valuenow={Math.round(horizontal.pos)}
          onPointerDown={(event) => startDrag("horizontal", event)}
          className={`absolute bottom-0 h-1.5 rounded-full bg-slate-300/45 transition-colors hover:bg-slate-200/80 ${
            visible ? "pointer-events-auto" : "pointer-events-none"
          } ${info.dragging ? "cursor-grabbing bg-slate-200/80" : "cursor-grab"}`}
          style={{ width: horizontal.thumb, transform: `translateX(${thumbLeft}px)` }}
        />
      </div>
    );
  };

  return (
    <>
      {renderVertical()}
      {renderHorizontal()}
    </>
  );
}

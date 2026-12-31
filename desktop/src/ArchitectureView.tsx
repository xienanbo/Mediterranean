import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  EDGE_COLOR,
  EDGE_LABEL,
  KIND_COLOR,
  KIND_LABEL,
  nodeKindLabel,
} from "./architecture/constants";
import { ArchitectureMinimap } from "./architecture/Minimap";
import { NodeCard } from "./architecture/NodeCard";
import { ArchitectureFilterPanel, ArchitectureViewControls } from "./architecture/ViewOverlays";
import { NodeDetailPanel } from "./architecture/DetailPanel";
import { routeEdge } from "./architecture/edgeRouting";
import { computeLayout } from "./architecture/layout";
import { NodeIcon } from "./architecture/icons";
import { useArchitectureData } from "./architecture/useArchitectureData";
import type { NodeMetricSample, TopologyNode } from "./architecture/types";
import { formatBps, truncate } from "./lib/format";
import { useMessageNotifier } from "./MessageCenter";

export default function ArchitectureView() {
  const notify = useMessageNotifier();
  const [hiddenKinds, setHiddenKinds] = useState<Set<string>>(new Set());
  const [accountFilter, setAccountFilter] = useState<string>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);
  const [fitScale, setFitScale] = useState(1);
  const [fitted, setFitted] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const [filtersCollapsed, setFiltersCollapsed] = useState(true);
  const [zoomActive, setZoomActive] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const autoFitRef = useRef(true);
  const zoomRef = useRef(1);
  const fitScaleRef = useRef(1);
  const prevLayoutWidthRef = useRef(0);
  const zoomTimerRef = useRef<number | null>(null);
  const pendingScrollRef = useRef<{ left: number; top: number } | null>(null);
  const selectNode = useCallback((id: string) => setSelectedId(id), []);
  const { graph, configs, runtime, error, busy, runtimeBusy, refreshRuntime, loadAll } =
    useArchitectureData(notify);

  useEffect(() => {
    setSelectedId((current) =>
      current && graph?.nodes.some((node) => node.id === current) ? current : null,
    );
  }, [graph]);

  useEffect(() => {
    if (!fullscreen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setFullscreen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [fullscreen]);

  const accountOptions = useMemo(() => {
    const map = new Map<string, string>();
    for (const node of graph?.nodes ?? []) {
      const id = node.meta.account_id;
      if (id) map.set(id, node.meta.account_name ?? id);
    }
    return Array.from(map.entries()).sort((a, b) => a[1].localeCompare(b[1]));
  }, [graph]);

  useEffect(() => {
    if (accountFilter !== "all" && !accountOptions.some(([id]) => id === accountFilter)) {
      setAccountFilter("all");
    }
  }, [accountFilter, accountOptions]);

  const visibleNodes = useMemo(
    () =>
      (graph?.nodes ?? []).filter((node) => {
        if (hiddenKinds.has(node.kind)) return false;
        if (
          accountFilter !== "all" &&
          node.meta.account_id &&
          node.meta.account_id !== accountFilter
        ) {
          return false;
        }
        return true;
      }),
    [graph, hiddenKinds, accountFilter],
  );
  const visibleIds = useMemo(() => new Set(visibleNodes.map((node) => node.id)), [visibleNodes]);
  const visibleEdges = useMemo(
    () =>
      (graph?.edges ?? []).filter(
        (edge) => visibleIds.has(edge.source) && visibleIds.has(edge.target),
      ),
    [graph, visibleIds],
  );
  const nodeById = useMemo(() => {
    const map = new Map<string, TopologyNode>();
    for (const node of graph?.nodes ?? []) map.set(node.id, node);
    return map;
  }, [graph]);

  const layout = useMemo(
    () => computeLayout(visibleNodes, visibleEdges, configs),
    [visibleNodes, visibleEdges, configs],
  );

  const metricsByNode = useMemo(() => {
    const map = new Map<string, NodeMetricSample>();
    for (const sample of runtime?.metrics ?? []) map.set(sample.node_id, sample);
    return map;
  }, [runtime]);

  const trafficEdges = useMemo(
    () =>
      (runtime?.traffic ?? []).filter(
        (flow) =>
          visibleIds.has(flow.source) &&
          visibleIds.has(flow.target) &&
          layout.placements.has(flow.source) &&
          layout.placements.has(flow.target),
      ),
    [runtime, visibleIds, layout.placements],
  );

  const structuralEdges = useMemo(() => {
    return visibleEdges.filter((edge) => {
      if (!layout.placements.has(edge.source) || !layout.placements.has(edge.target)) return false;
      const source = nodeById.get(edge.source);
      const target = nodeById.get(edge.target);
      if (!source || !target) return false;
      if (
        edge.kind === "hosted_on" ||
        edge.kind === "forwards_to" ||
        edge.kind === "uses_middleware"
      ) {
        return true;
      }
      if (edge.kind === "bound_to" && source.kind === "cloud_eip") {
        return target.kind === "cloud_instance" || target.kind === "cloud_elb";
      }
      return false;
    });
  }, [visibleEdges, nodeById, layout.placements]);

  const selectedNode = selectedId ? (nodeById.get(selectedId) ?? null) : null;
  const connectedEdges = useMemo(() => {
    if (!selectedId) return [];
    return visibleEdges.filter((edge) => edge.source === selectedId || edge.target === selectedId);
  }, [visibleEdges, selectedId]);
  const connectedTraffic = useMemo(() => {
    if (!selectedId) return [];
    return trafficEdges.filter((flow) => flow.source === selectedId || flow.target === selectedId);
  }, [trafficEdges, selectedId]);

  const counts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const node of graph?.nodes ?? []) {
      map[node.kind] = (map[node.kind] ?? 0) + 1;
    }
    return map;
  }, [graph]);

  const labelOf = useCallback(
    (id: string) => {
      const node = nodeById.get(id);
      if (!node) return id;
      return node.sublabel ? `${node.label} (${node.sublabel})` : node.label;
    },
    [nodeById],
  );

  function toggleKind(kind: string) {
    setHiddenKinds((prev) => {
      const next = new Set(prev);
      if (next.has(kind)) next.delete(kind);
      else next.add(kind);
      return next;
    });
  }

  const visibleEdgeKinds = useMemo(() => {
    const set = new Set<string>();
    for (const edge of structuralEdges) set.add(edge.kind);
    if (trafficEdges.some((flow) => flow.kind === "service_call")) set.add("service_call");
    if (trafficEdges.some((flow) => flow.kind === "tool_traffic")) set.add("tool_traffic");
    return set;
  }, [structuralEdges, trafficEdges]);

  const selectedMetrics = selectedNode ? (metricsByNode.get(selectedNode.id) ?? null) : null;
  const selectedServices =
    selectedNode && layout.embedded.servicesByServer.get(selectedNode.id)
      ? (layout.embedded.servicesByServer.get(selectedNode.id) ?? [])
      : [];

  // Zoom is relative to the fit-width baseline: 1 = 100% (the page fits the
  // current viewport). Users can zoom in above 100% or out below it.
  const MIN_ZOOM = 0.25;
  const MAX_ZOOM = 2.5;
  const clampZoom = (value: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value));

  const markZoomActive = useCallback(() => {
    setZoomActive(true);
    if (zoomTimerRef.current !== null) {
      window.clearTimeout(zoomTimerRef.current);
    }
    zoomTimerRef.current = window.setTimeout(() => {
      zoomTimerRef.current = null;
      setZoomActive(false);
    }, 900);
  }, []);

  useEffect(
    () => () => {
      if (zoomTimerRef.current !== null) {
        window.clearTimeout(zoomTimerRef.current);
      }
    },
    [],
  );

  const zoomTo = useCallback(
    (targetZoom: number, anchorClientX?: number, anchorClientY?: number) => {
      const el = scrollRef.current;
      if (!el) return;
      const current = zoomRef.current;
      const next = clampZoom(targetZoom);
      if (Math.abs(next - current) < 0.001) return;
      const fit = fitScaleRef.current;
      const currentScale = fit * current;
      const nextScale = fit * next;
      const rect = el.getBoundingClientRect();
      const anchorX = anchorClientX !== undefined ? anchorClientX - rect.left : el.clientWidth / 2;
      const anchorY = anchorClientY !== undefined ? anchorClientY - rect.top : el.clientHeight / 2;
      const oldOffsetX = Math.max(0, (el.clientWidth - layout.width * currentScale) / 2);
      const worldX = (el.scrollLeft + anchorX - oldOffsetX) / currentScale;
      const worldY = (el.scrollTop + anchorY) / currentScale;
      const newOffsetX = Math.max(0, (el.clientWidth - layout.width * nextScale) / 2);
      const targetLeft = Math.max(0, worldX * nextScale + newOffsetX - anchorX);
      const targetTop = Math.max(0, worldY * nextScale - anchorY);
      zoomRef.current = next;
      pendingScrollRef.current = { left: targetLeft, top: targetTop };
      setZoom(next);
    },
    [layout.width],
  );

  const computeFitScale = useCallback(() => {
    const el = scrollRef.current;
    if (!el || el.clientWidth === 0) return fitScaleRef.current;
    return Math.max(0.05, Math.min(1, (el.clientWidth - 8) / layout.width));
  }, [layout.width]);

  const fitWidth = useCallback(() => {
    const el = scrollRef.current;
    if (!el || el.clientWidth === 0) return;
    const nextFit = computeFitScale();
    pendingScrollRef.current = null;
    fitScaleRef.current = nextFit;
    setFitScale(nextFit);
    zoomRef.current = 1;
    setZoom(1);
  }, [computeFitScale]);

  const recomputeFitScale = useCallback(() => {
    const el = scrollRef.current;
    if (!el || el.clientWidth === 0) return;
    const nextFit = computeFitScale();
    fitScaleRef.current = nextFit;
    setFitScale(nextFit);
  }, [computeFitScale]);

  useEffect(() => {
    zoomRef.current = zoom;
  }, [zoom]);

  useLayoutEffect(() => {
    const pending = pendingScrollRef.current;
    const el = scrollRef.current;
    if (pending && el) {
      el.scrollLeft = pending.left;
      el.scrollTop = pending.top;
      pendingScrollRef.current = null;
    }
  }, [zoom, fitScale]);

  const hasContent = Boolean(graph && visibleNodes.length > 0);
  const viewKey = `${accountFilter}|${Array.from(hiddenKinds).sort().join(",")}|${fullscreen}`;

  // Fit to width (100%) and reset the viewport only when entering the page or
  // changing filters/fullscreen — background data refreshes must not reset the
  // user's scroll position.
  useLayoutEffect(() => {
    if (!hasContent) {
      setFitted(false);
      prevLayoutWidthRef.current = layout.width;
      return;
    }
    autoFitRef.current = true;
    fitWidth();
    prevLayoutWidthRef.current = layout.width;
    const el = scrollRef.current;
    if (el) {
      el.scrollLeft = 0;
      el.scrollTop = 0;
    }
    // Reveal only after the initial fit has been applied so the canvas never
    // paints at an intermediate scale.
    setFitted(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewKey, hasContent]);

  // When live data changes the layout width, keep the current relative zoom
  // and scroll position instead of jumping back to the top.
  useLayoutEffect(() => {
    if (!hasContent) {
      prevLayoutWidthRef.current = layout.width;
      return;
    }
    if (prevLayoutWidthRef.current === 0) {
      prevLayoutWidthRef.current = layout.width;
      return;
    }
    if (prevLayoutWidthRef.current === layout.width) return;
    prevLayoutWidthRef.current = layout.width;
    const el = scrollRef.current;
    const nextFit = computeFitScale();
    if (!el) {
      fitScaleRef.current = nextFit;
      setFitScale(nextFit);
      return;
    }
    const oldScale = fitScaleRef.current * zoomRef.current;
    const newScale = nextFit * zoomRef.current;
    const ratio = oldScale > 0 ? newScale / oldScale : 1;
    pendingScrollRef.current = {
      left: el.scrollLeft * ratio,
      top: el.scrollTop * ratio,
    };
    fitScaleRef.current = nextFit;
    setFitScale(nextFit);
  }, [layout.width, hasContent, computeFitScale]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      if (autoFitRef.current) fitWidth();
      else recomputeFitScale();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [fitWidth, recomputeFitScale, fullscreen, graph, hiddenKinds, accountFilter]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      autoFitRef.current = false;
      markZoomActive();
      const factor = Math.exp(-event.deltaY * 0.0015);
      const next = zoomRef.current * factor;
      if (event.deltaY > 0) {
        // Zoom out keeps the viewport center stable.
        zoomTo(next);
      } else {
        // Zoom in anchors at the mouse pointer.
        zoomTo(next, event.clientX, event.clientY);
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoomTo, markZoomActive, fullscreen, graph, hiddenKinds, accountFilter]);

  function stepZoom(delta: number) {
    autoFitRef.current = false;
    markZoomActive();
    zoomTo(zoomRef.current + delta);
  }

  function setZoomCentered(target: number) {
    autoFitRef.current = false;
    markZoomActive();
    zoomTo(target);
  }

  const minimapNodes = useMemo(
    () =>
      visibleNodes.flatMap((node) => {
        const placement = layout.placements.get(node.id);
        if (!placement) return [];
        return [
          {
            id: node.id,
            x: placement.x,
            y: placement.y,
            w: placement.w,
            h: placement.h,
            color: KIND_COLOR[node.kind]?.stroke ?? "#94a3b8",
          },
        ];
      }),
    [visibleNodes, layout.placements],
  );

  const scale = fitScale * zoom;

  return (
    <div
      className={
        fullscreen
          ? "fixed inset-0 z-[100] flex min-h-0 min-w-0 bg-ink-950 text-xs"
          : "flex min-h-0 min-w-0 flex-1"
      }
    >
      <main className="relative flex min-w-0 flex-1 flex-col overflow-hidden text-xs">
        <div className="absolute right-3 top-3 z-50 flex items-center gap-1.5 text-xs">
          <button
            type="button"
            onClick={() => void refreshRuntime()}
            disabled={runtimeBusy || busy}
            className="rounded-lg border border-ink-600 bg-ink-950/95 px-2.5 py-1.5 text-slate-300 shadow-2xl backdrop-blur-sm transition-colors hover:border-sky-500 hover:text-sky-300 disabled:opacity-50"
            title="只刷新监控指标与实时流量"
          >
            {runtimeBusy ? "采集指标/流量…" : "刷新指标/流量"}
          </button>
          <button
            type="button"
            onClick={loadAll}
            disabled={busy || runtimeBusy}
            className="rounded-lg bg-sky-600/95 px-2.5 py-1.5 text-white shadow-2xl backdrop-blur-sm transition-colors hover:bg-sky-500 disabled:opacity-50"
            title="重新加载架构图并刷新指标/流量"
          >
            {busy ? "加载中…" : "刷新全部"}
          </button>
        </div>

        {error && (
          <div className="mx-3 mt-14 mb-2 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
            {error}
          </div>
        )}
        {graph && visibleNodes.length === 0 && (
          <div className="m-3 rounded border border-ink-700 bg-ink-900 p-6 text-center text-slate-500">
            {graph.nodes.length === 0
              ? "暂无架构数据：请在左侧资源列表添加主机、云平台账号或 Nacos 并同步资源与服务。"
              : "当前筛选条件下没有节点，请调整云账号或分类筛选。"}
          </div>
        )}

        {graph && visibleNodes.length > 0 && (
          <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
            <div
              ref={scrollRef}
              className="min-h-0 min-w-0 flex-1 overflow-auto bg-ink-950/80"
              style={{ visibility: fitted ? "visible" : "hidden" }}
            >
              <div
                style={{
                  width: layout.width * scale,
                  height: layout.height * scale,
                  marginLeft: "auto",
                  marginRight: "auto",
                }}
              >
                <div
                  onClick={() => setSelectedId(null)}
                  style={{
                    width: layout.width,
                    height: layout.height,
                    position: "relative",
                    transform: `scale(${scale})`,
                    transformOrigin: "top left",
                  }}
                >
                  {/* container panels */}
                  {layout.panels.map((panel, index) => {
                    const toneClass =
                      panel.tone === "region"
                        ? "border-ink-600/80 bg-ink-900/25"
                        : panel.tone === "ingress"
                          ? "border-sky-800/60 bg-sky-950/15"
                          : panel.tone === "vpc"
                            ? "border-teal-800/60 bg-teal-950/10"
                            : panel.tone === "subnet"
                              ? "border-dashed border-teal-700/50 bg-teal-950/5"
                              : panel.tone === "registry"
                                ? "border-violet-800/60 bg-violet-950/10"
                                : panel.tone === "hosts"
                                  ? "border-emerald-800/60 bg-emerald-950/10"
                                  : panel.tone === "storage"
                                    ? "border-slate-700/70 bg-slate-900/30"
                                    : "border-transparent bg-transparent";
                    return (
                      <div
                        key={`panel-${index}`}
                        className={`absolute z-0 rounded-xl border ${toneClass} ${
                          panel.nodeId ? "cursor-pointer" : ""
                        }`}
                        style={{
                          left: panel.x,
                          top: panel.y,
                          width: panel.w,
                          height: panel.h,
                        }}
                        onClick={(event) => {
                          if (panel.nodeId) {
                            event.stopPropagation();
                            setSelectedId(panel.nodeId);
                          }
                        }}
                      >
                        <div className="flex items-baseline gap-2 px-3 pt-2">
                          <span
                            className={`text-[11px] font-semibold tracking-wide ${
                              panel.tone === "region"
                                ? "text-slate-200"
                                : panel.tone === "ingress"
                                  ? "text-sky-300"
                                  : panel.tone === "vpc"
                                    ? "text-teal-300"
                                    : panel.tone === "subnet"
                                      ? "text-teal-200/70"
                                      : panel.tone === "registry"
                                        ? "text-violet-300"
                                        : panel.tone === "hosts"
                                          ? "text-emerald-300"
                                          : panel.tone === "storage"
                                            ? "text-slate-300"
                                            : "text-slate-400"
                            }`}
                          >
                            {panel.label}
                          </span>
                          {panel.sublabel && (
                            <span className="truncate text-[10px] text-slate-500">
                              {panel.sublabel}
                            </span>
                          )}
                        </div>
                        {panel.tags && panel.tags.length > 0 && (
                          <div className="mt-1 flex flex-wrap items-center gap-1 px-3">
                            {panel.tags.map((id) => {
                              const tagNode = nodeById.get(id);
                              if (!tagNode) return null;
                              const isCert = tagNode.kind === "cloud_certificate";
                              const isEip = tagNode.kind === "cloud_eip";
                              const tagLabel = isCert
                                ? tagNode.label
                                : isEip
                                  ? `EIP ${tagNode.meta.public_ip ?? tagNode.label}`
                                  : tagNode.kind === "cloud_listener"
                                    ? `监听器 ${tagNode.meta.protocol ?? "TCP"}:${tagNode.meta.protocol_port ?? "?"}`
                                    : tagNode.label;
                              const tagClass = isCert
                                ? "border-violet-700/70 bg-violet-950/40 text-violet-200 hover:border-violet-400"
                                : isEip
                                  ? "border-amber-800/70 bg-amber-950/40 text-amber-200 hover:border-amber-400"
                                  : "border-indigo-800/70 bg-indigo-950/40 text-indigo-200 hover:border-indigo-400";
                              const tagTitle = isCert
                                ? `SSL 证书 ${tagNode.label}${
                                    tagNode.meta.domain ? ` · 域名 ${tagNode.meta.domain}` : ""
                                  }${
                                    tagNode.meta.expire_time
                                      ? ` · 到期 ${tagNode.meta.expire_time}`
                                      : ""
                                  } · 点击查看证书详情`
                                : isEip
                                  ? `弹性公网 IP ${tagNode.meta.public_ip ?? tagNode.label}${
                                      tagNode.meta.bandwidth_size
                                        ? ` · 带宽 ${tagNode.meta.bandwidth_size}`
                                        : ""
                                    } · 点击查看 IP 详情`
                                  : `${nodeKindLabel(tagNode.kind)} ${tagNode.label} · 点击查看详情`;
                              return (
                                <button
                                  key={id}
                                  type="button"
                                  title={tagTitle}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    setSelectedId(id);
                                  }}
                                  className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[9px] ${tagClass} ${
                                    selectedId === id ? "ring-1 ring-slate-100" : ""
                                  }`}
                                >
                                  <NodeIcon kind={tagNode.kind} size={10} />
                                  {tagLabel}
                                </button>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })}

                  {/* empty / other VPCs in the main region */}
                  {layout.emptyVpcs.map((box) => (
                    <div
                      key={box.vpc.id}
                      className="absolute z-0 cursor-pointer rounded-xl border border-teal-900/60 bg-teal-950/5 p-2.5"
                      style={{
                        left: box.x,
                        top: box.y,
                        width: box.w,
                        height: box.h,
                      }}
                      onClick={(event) => {
                        event.stopPropagation();
                        setSelectedId(box.vpc.id);
                      }}
                    >
                      <div className="flex items-center gap-1.5">
                        <span
                          className="text-teal-400"
                          style={{ color: KIND_COLOR.cloud_vpc.stroke }}
                        >
                          <NodeIcon kind="cloud_vpc" size={13} />
                        </span>
                        <span className="truncate text-[11px] font-semibold text-teal-200">
                          VPC · {box.vpc.label}
                        </span>
                        <span className="ml-auto rounded border border-ink-600 bg-ink-800 px-1.5 py-0.5 text-[9px] text-slate-400">
                          空
                        </span>
                      </div>
                      <div className="mt-0.5 truncate font-mono text-[9px] text-slate-500">
                        {box.vpc.sublabel ?? box.vpc.meta.cidr ?? "-"}
                      </div>
                      <div className="mt-1.5 flex flex-wrap gap-1">
                        {box.subnets.length === 0 && box.nodes.length === 0 && (
                          <span className="text-[9px] text-slate-600">
                            仅默认网络，无实例/中间件
                          </span>
                        )}
                        {box.subnets.map((subnet) => (
                          <button
                            key={subnet.id}
                            onClick={(event) => {
                              event.stopPropagation();
                              setSelectedId(subnet.id);
                            }}
                            className="inline-flex items-center gap-1 rounded border border-teal-900/60 bg-teal-950/30 px-1.5 py-0.5 text-[9px] text-teal-200 hover:border-teal-500"
                          >
                            子网 {subnet.label}
                            {subnet.sublabel ? ` · ${subnet.sublabel}` : ""}
                          </button>
                        ))}
                        {box.nodes.map((node) => (
                          <button
                            key={node.id}
                            onClick={(event) => {
                              event.stopPropagation();
                              setSelectedId(node.id);
                            }}
                            className="inline-flex items-center gap-1 rounded border border-ink-600 bg-ink-900 px-1.5 py-0.5 text-[9px] text-slate-300 hover:border-sky-500"
                          >
                            {node.label}
                          </button>
                        ))}
                      </div>
                    </div>
                  ))}

                  {/* other regions: every VPC is its own area */}
                  {layout.secondary.map((box) => {
                    const totalNodes =
                      box.looseNodes.length +
                      box.vpcs.reduce((sum, info) => sum + 1 + info.subnets.length, 0);
                    return (
                      <div
                        key={box.region}
                        className="absolute z-0 overflow-hidden rounded-xl border border-ink-700 bg-ink-900/50 p-2.5"
                        style={{
                          left: box.x,
                          top: box.y,
                          width: box.w,
                          height: box.h,
                        }}
                      >
                        <div className="flex items-center gap-2 text-[11px] font-semibold text-slate-300">
                          区域 {box.region}
                          <span className="text-[10px] font-normal text-slate-500">
                            {totalNodes} 项 · {box.vpcs.length} 个 VPC
                          </span>
                        </div>
                        <div className="mt-1.5 flex flex-wrap gap-1.5">
                          {box.vpcs.map((info) => (
                            <button
                              key={info.vpc.id}
                              onClick={(event) => {
                                event.stopPropagation();
                                setSelectedId(info.vpc.id);
                              }}
                              className="min-w-[140px] flex-1 rounded-lg border border-teal-900/50 bg-teal-950/20 px-2 py-1 text-left hover:border-teal-500"
                            >
                              <div className="flex items-center gap-1 text-[10px] font-medium text-teal-200">
                                <NodeIcon kind="cloud_vpc" size={11} />
                                {info.vpc.label}
                                <span className="ml-auto rounded bg-ink-800 px-1 text-[8px] text-slate-500">
                                  空
                                </span>
                              </div>
                              <div className="mt-0.5 flex flex-wrap gap-1">
                                {info.subnets.map((subnet) => (
                                  <span
                                    key={subnet.id}
                                    className="rounded bg-ink-900 px-1 py-0.5 font-mono text-[9px] text-slate-400"
                                  >
                                    {subnet.label} {subnet.sublabel ?? ""}
                                  </span>
                                ))}
                              </div>
                            </button>
                          ))}
                        </div>
                        {box.looseNodes.length > 0 && (
                          <div className="mt-1.5 flex flex-wrap gap-1">
                            {box.looseNodes.map((node) => (
                              <button
                                key={node.id}
                                onClick={(event) => {
                                  event.stopPropagation();
                                  setSelectedId(node.id);
                                }}
                                className="inline-flex items-center gap-1 rounded border border-ink-700 bg-ink-900 px-1.5 py-0.5 text-[9px] text-slate-400 hover:border-sky-500"
                              >
                                <span
                                  className="inline-block h-1.5 w-1.5 rounded-full"
                                  style={{
                                    backgroundColor: KIND_COLOR[node.kind]?.stroke ?? "#94a3b8",
                                  }}
                                />
                                {KIND_LABEL[node.kind] ?? node.kind} {node.label}
                              </button>
                            ))}
                          </div>
                        )}
                      </div>
                    );
                  })}

                  {/* section headings inside the right column */}
                  {layout.headings.map((heading, index) => (
                    <div
                      key={`heading-${index}`}
                      className="pointer-events-none absolute z-10 text-[10px] font-semibold tracking-wide text-emerald-300/80"
                      style={{ left: heading.x, top: heading.y }}
                    >
                      {heading.label}
                    </div>
                  ))}

                  {/* footer chips (unbound security groups) */}

                  {layout.footer && (
                    <div
                      className="absolute z-0 flex flex-wrap content-start items-center gap-1.5"
                      style={{
                        left: layout.footer.x,
                        top: layout.footer.y,
                        width: layout.footer.w,
                        height: layout.footer.h,
                      }}
                    >
                      <span className="w-full text-[10px] font-medium text-rose-300/80">
                        安全组（未绑定到中间件）
                      </span>
                      {layout.footer.sgIds.map((id) => {
                        const node = nodeById.get(id);
                        if (!node) return null;
                        return (
                          <button
                            key={id}
                            onClick={(event) => {
                              event.stopPropagation();
                              setSelectedId(id);
                            }}
                            className="rounded border border-rose-900/60 bg-rose-950/30 px-1.5 py-0.5 text-[10px] text-rose-200 hover:border-rose-500"
                          >
                            {node.label}
                          </button>
                        );
                      })}
                    </div>
                  )}

                  {/* edges: structural (EIP bound / ELB forwarding / hosted_on) + live traffic */}
                  <svg
                    className="pointer-events-none absolute left-0 top-0 z-10"
                    width={layout.width}
                    height={layout.height}
                  >
                    {structuralEdges.map((edge, index) => {
                      const source = layout.placements.get(edge.source);
                      const target = layout.placements.get(edge.target);
                      if (!source || !target) return null;
                      const geo = routeEdge(source, target, layout.route, index);
                      const color = EDGE_COLOR[edge.kind] ?? "#64748b";
                      const related =
                        selectedId !== null &&
                        (edge.source === selectedId || edge.target === selectedId);
                      const dimmed = selectedId !== null && !related;
                      const baseOpacity =
                        edge.kind === "forwards_to"
                          ? 0.45
                          : edge.kind === "uses_middleware"
                            ? 0.36
                            : 0.62;
                      const baseWidth = edge.kind === "bound_to" ? 1.4 : 1.5;
                      return (
                        <g
                          key={`rel-${edge.source}-${edge.target}-${edge.kind}-${index}`}
                          opacity={dimmed ? 0.08 : 1}
                        >
                          {related && (
                            <path
                              d={geo.d}
                              fill="none"
                              stroke={color}
                              strokeWidth={8}
                              strokeLinecap="round"
                              opacity={0.22}
                            />
                          )}
                          <path
                            d={geo.d}
                            fill="none"
                            stroke={color}
                            strokeWidth={related ? baseWidth + 1.4 : baseWidth}
                            strokeDasharray={
                              edge.kind === "hosted_on"
                                ? "5 4"
                                : edge.kind === "uses_middleware"
                                  ? "3 3"
                                  : undefined
                            }
                            opacity={related ? 1 : baseOpacity}
                            style={
                              related ? { filter: `drop-shadow(0 0 4px ${color})` } : undefined
                            }
                          />
                          <circle cx={geo.tx} cy={geo.ty} r={related ? 3.6 : 2.4} fill={color} />
                          <title>
                            {`${EDGE_LABEL[edge.kind] ?? edge.kind}: ${labelOf(edge.source)} → ${labelOf(edge.target)}${
                              edge.label ? ` (${edge.label})` : ""
                            }`}
                          </title>
                        </g>
                      );
                    })}
                    {trafficEdges.map((flow, index) => {
                      const source = layout.placements.get(flow.source);
                      const target = layout.placements.get(flow.target);
                      if (!source || !target) return null;
                      const geo = routeEdge(source, target, layout.route, index);
                      const color = EDGE_COLOR[flow.kind] ?? "#22d3ee";
                      const labelText = `${flow.label ? `${truncate(flow.label, 18)} · ` : ""}↑${formatBps(flow.out_bps)} ↓${formatBps(flow.in_bps)} · ${flow.connections}连接`;
                      const labelW = Math.min(230, Math.max(76, labelText.length * 5.2 + 14));
                      const related =
                        selectedId !== null &&
                        (flow.source === selectedId || flow.target === selectedId);
                      const dimmed = selectedId !== null && !related;
                      return (
                        <g key={`flow-${index}`} opacity={dimmed ? 0.08 : 1}>
                          <path
                            d={geo.d}
                            fill="none"
                            stroke={color}
                            strokeWidth={related ? 3.6 : 2.2}
                            opacity={related ? 0.4 : 0.28}
                          />
                          <path
                            d={geo.d}
                            fill="none"
                            stroke={color}
                            strokeWidth={related ? 3.2 : 2}
                            strokeDasharray="8 6"
                            style={
                              related ? { filter: `drop-shadow(0 0 5px ${color})` } : undefined
                            }
                          />
                          <circle cx={geo.tx} cy={geo.ty} r={related ? 4.2 : 3} fill={color} />
                          <g transform={`translate(${geo.mx - labelW / 2}, ${geo.my - 10})`}>
                            <rect
                              width={labelW}
                              height={20}
                              rx={5}
                              fill="#0b0f14"
                              stroke={color}
                              strokeOpacity={related ? 1 : 0.6}
                              strokeWidth={related ? 1.4 : 1}
                            />
                            <text
                              x={labelW / 2}
                              y={13}
                              textAnchor="middle"
                              fontSize={9}
                              fontWeight={related ? 600 : undefined}
                              fill="#e2e8f0"
                            >
                              {labelText}
                            </text>
                          </g>
                          <title>
                            {`${EDGE_LABEL[flow.kind] ?? flow.kind}: ${labelOf(flow.source)} → ${labelOf(flow.target)}${
                              flow.label ? ` (${flow.label})` : ""
                            } · ${formatBps(flow.out_bps)} out / ${formatBps(flow.in_bps)} in · ${flow.connections} 连接`}
                          </title>
                        </g>
                      );
                    })}
                  </svg>

                  {/* node cards */}
                  {visibleNodes.map((node) => {
                    const placement = layout.placements.get(node.id);
                    if (!placement) return null;
                    const sshHost = layout.embedded.hostByServer.get(node.id) ?? null;
                    return (
                      <div key={node.id} data-arch-card className="contents">
                        <NodeCard
                          node={node}
                          placement={placement}
                          selected={node.id === selectedId}
                          layout={layout}
                          metrics={metricsByNode.get(node.id) ?? null}
                          hostMetrics={sshHost ? (metricsByNode.get(sshHost.id) ?? null) : null}
                          configs={configs}
                          onSelectNode={selectNode}
                        />
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
            <ArchitectureMinimap
              layout={layout}
              placedNodes={minimapNodes}
              zoom={scale}
              zoomPercent={zoom}
              scrollRef={scrollRef}
            />

            <ArchitectureFilterPanel
              collapsed={filtersCollapsed}
              onToggleCollapsed={() => setFiltersCollapsed((v) => !v)}
              visibleNodeCount={visibleNodes.length}
              accountFilter={accountFilter}
              accountOptions={accountOptions}
              onAccountChange={(value) => {
                setAccountFilter(value);
                setSelectedId(null);
              }}
              counts={counts}
              hiddenKinds={hiddenKinds}
              onToggleKind={toggleKind}
              visibleEdgeKinds={visibleEdgeKinds}
              collectedAt={runtime?.collected_at ?? null}
            />

            <ArchitectureViewControls
              zoom={zoom}
              zoomActive={zoomActive}
              fullscreen={fullscreen}
              onStepZoom={stepZoom}
              onResetZoom={() => setZoomCentered(1)}
              onFitWidth={() => {
                autoFitRef.current = true;
                fitWidth();
              }}
              onToggleFullscreen={() => setFullscreen((v) => !v)}
            />

            {selectedNode && (
              <NodeDetailPanel
                selectedNode={selectedNode}
                selectedMetrics={selectedMetrics}
                selectedServices={selectedServices}
                connectedTraffic={connectedTraffic}
                connectedEdges={connectedEdges}
                labelOf={labelOf}
                onSelect={selectNode}
                onClose={() => setSelectedId(null)}
              />
            )}
          </div>
        )}
      </main>
    </div>
  );
}

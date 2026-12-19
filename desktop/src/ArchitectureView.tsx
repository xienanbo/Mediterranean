import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface TopologyNode {
  id: string;
  kind: string;
  label: string;
  sublabel: string | null;
  meta: Record<string, string>;
}

interface TopologyEdge {
  source: string;
  target: string;
  kind: string;
  label: string | null;
}

interface TopologyGraph {
  nodes: TopologyNode[];
  edges: TopologyEdge[];
  generated_at: string;
}

const KIND_ORDER = [
  "cloud_instance",
  "cloud_evs",
  "cloud_eip",
  "cloud_bandwidth",
  "cloud_elb",
  "cloud_listener",
  "cloud_certificate",
  "cloud_vpc",
  "cloud_subnet",
  "cloud_security_group",
  "cloud_hss_host",
  "cloud_rds",
  "cloud_dcs",
  "cloud_dcs_node",
  "cloud_rocketmq",
  "cloud_smn_topic",
  "cloud_obs_bucket",
  "cloud_kms_key",
  "cloud_keypair",
  "host",
  "registry",
  "service",
  "service_instance",
];

const KIND_LABEL: Record<string, string> = {
  cloud_instance: "ECS 实例",
  cloud_evs: "云硬盘 EVS",
  cloud_eip: "弹性公网 IP",
  cloud_bandwidth: "EIP 带宽",
  cloud_elb: "负载均衡 ELB",
  cloud_listener: "监听器",
  cloud_certificate: "SSL 证书",
  cloud_vpc: "VPC",
  cloud_subnet: "子网",
  cloud_security_group: "安全组",
  cloud_hss_host: "HSS 主机",
  cloud_rds: "RDS 实例",
  cloud_dcs: "Redis 实例",
  cloud_dcs_node: "Redis 节点",
  cloud_rocketmq: "RocketMQ 实例",
  cloud_smn_topic: "SMN 主题",
  cloud_obs_bucket: "OBS 桶",
  cloud_kms_key: "KMS 密钥",
  cloud_keypair: "SSH 密钥对",
  host: "主机",
  registry: "注册中心",
  service: "服务",
  service_instance: "服务实例",
};

const KIND_COLOR: Record<string, { fill: string; stroke: string; text: string }> = {
  cloud_instance: { fill: "#1e293b", stroke: "#60a5fa", text: "#dbeafe" },
  cloud_evs: { fill: "#1f2937", stroke: "#38bdf8", text: "#e0f2fe" },
  cloud_eip: { fill: "#2a2418", stroke: "#f59e0b", text: "#fef3c7" },
  cloud_bandwidth: { fill: "#2a2418", stroke: "#fbbf24", text: "#fef3c7" },
  cloud_elb: { fill: "#1b2b3a", stroke: "#22d3ee", text: "#cffafe" },
  cloud_listener: { fill: "#172554", stroke: "#818cf8", text: "#e0e7ff" },
  cloud_certificate: { fill: "#2a1f3d", stroke: "#c084fc", text: "#f3e8ff" },
  cloud_vpc: { fill: "#102a2a", stroke: "#2dd4bf", text: "#ccfbf1" },
  cloud_subnet: { fill: "#102a2a", stroke: "#5eead4", text: "#ccfbf1" },
  cloud_security_group: { fill: "#2b1d24", stroke: "#fb7185", text: "#ffe4e6" },
  cloud_hss_host: { fill: "#2b1d1d", stroke: "#f87171", text: "#fee2e2" },
  cloud_rds: { fill: "#1c2a1c", stroke: "#4ade80", text: "#dcfce7" },
  cloud_dcs: { fill: "#2a1d22", stroke: "#f472b6", text: "#fce7f3" },
  cloud_dcs_node: { fill: "#2a1d22", stroke: "#f9a8d4", text: "#fce7f3" },
  cloud_rocketmq: { fill: "#2a1f16", stroke: "#fb923c", text: "#ffedd5" },
  cloud_smn_topic: { fill: "#1f2a1f", stroke: "#86efac", text: "#dcfce7" },
  cloud_obs_bucket: { fill: "#1f2937", stroke: "#94a3b8", text: "#e2e8f0" },
  cloud_kms_key: { fill: "#2b1d2e", stroke: "#d8b4fe", text: "#f3e8ff" },
  cloud_keypair: { fill: "#2b1d2e", stroke: "#a78bfa", text: "#ede9fe" },
  host: { fill: "#0f2a24", stroke: "#34d399", text: "#d1fae5" },
  registry: { fill: "#2b1d2e", stroke: "#c084fc", text: "#f3e8ff" },
  service: { fill: "#1b2b3a", stroke: "#38bdf8", text: "#e0f2fe" },
  service_instance: { fill: "#26241a", stroke: "#fbbf24", text: "#fef3c7" },
};

const EDGE_COLOR: Record<string, string> = {
  hosted_on: "#38bdf8",
  attached_to: "#38bdf8",
  encrypted_by: "#d8b4fe",
  bound_to: "#f59e0b",
  uses_bandwidth: "#fbbf24",
  in_vpc: "#2dd4bf",
  in_subnet: "#5eead4",
  uses_security_group: "#fb7185",
  protects: "#f87171",
  has_listener: "#818cf8",
  uses_cert: "#c084fc",
  node_of: "#f472b6",
  registered_in: "#c084fc",
  instance_of: "#34d399",
  runs_on: "#fbbf24",
};

const EDGE_LABEL: Record<string, string> = {
  hosted_on: "云实例→主机",
  attached_to: "挂载磁盘",
  encrypted_by: "加密密钥",
  bound_to: "绑定",
  uses_bandwidth: "使用带宽",
  in_vpc: "所属 VPC",
  in_subnet: "所属子网",
  uses_security_group: "使用安全组",
  protects: "安全防护",
  has_listener: "监听器",
  uses_cert: "使用证书",
  node_of: "节点归属",
  registered_in: "注册于",
  instance_of: "服务→实例",
  runs_on: "实例→主机",
};

const COLUMN_OF_KIND: Record<string, number> = {
  cloud_eip: 0,
  cloud_bandwidth: 0,
  cloud_obs_bucket: 0,
  cloud_smn_topic: 0,
  cloud_keypair: 0,
  registry: 0,
  cloud_elb: 1,
  cloud_certificate: 1,
  cloud_vpc: 1,
  cloud_security_group: 1,
  cloud_listener: 2,
  cloud_subnet: 2,
  cloud_rds: 2,
  cloud_dcs: 2,
  cloud_rocketmq: 2,
  cloud_kms_key: 2,
  service: 2,
  cloud_instance: 3,
  cloud_evs: 3,
  cloud_hss_host: 3,
  cloud_dcs_node: 3,
  service_instance: 3,
  host: 4,
};

const COLUMN_COUNT = 5;
const CARD_W = 204;
const CARD_H = 46;
const COL_GAP = 252;
const ROW_GAP = 64;
const PAD_X = 24;
const PAD_Y = 28;

function truncate(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

export default function ArchitectureView() {
  const [graph, setGraph] = useState<TopologyGraph | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [hiddenKinds, setHiddenKinds] = useState<Set<string>>(new Set());
  const [accountFilter, setAccountFilter] = useState<string>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const data = await invoke<TopologyGraph>("get_architecture_graph");
      setGraph(data);
      setSelectedId((current) =>
        current && data.nodes.some((n) => n.id === current) ? current : null,
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const accountOptions = useMemo(() => {
    const map = new Map<string, string>();
    for (const node of graph?.nodes ?? []) {
      const id = node.meta.account_id;
      if (id) {
        map.set(id, node.meta.account_name ?? id);
      }
    }
    return Array.from(map.entries()).sort((a, b) => a[1].localeCompare(b[1]));
  }, [graph]);

  useEffect(() => {
    if (
      accountFilter !== "all" &&
      !accountOptions.some(([id]) => id === accountFilter)
    ) {
      setAccountFilter("all");
    }
  }, [accountFilter, accountOptions]);

  const visibleNodes = useMemo(
    () =>
      (graph?.nodes ?? []).filter((n) => {
        if (hiddenKinds.has(n.kind)) return false;
        if (
          accountFilter !== "all" &&
          n.meta.account_id &&
          n.meta.account_id !== accountFilter
        ) {
          return false;
        }
        return true;
      }),
    [graph, hiddenKinds, accountFilter],
  );

  const layout = useMemo(() => {
    const byColumn = new Map<number, TopologyNode[]>();
    for (const node of visibleNodes) {
      const col = COLUMN_OF_KIND[node.kind] ?? 0;
      const list = byColumn.get(col) ?? [];
      list.push(node);
      byColumn.set(col, list);
    }
    const positions = new Map<string, { x: number; y: number }>();
    let maxRows = 0;
    for (const [col, list] of byColumn) {
      list.sort((a, b) => a.label.localeCompare(b.label) || a.id.localeCompare(b.id));
      maxRows = Math.max(maxRows, list.length);
      list.forEach((node, index) => {
        positions.set(node.id, {
          x: PAD_X + col * COL_GAP,
          y: PAD_Y + index * ROW_GAP,
        });
      });
    }
    const width = PAD_X * 2 + COLUMN_COUNT * COL_GAP - (COL_GAP - CARD_W) + 110;
    const height = Math.max(320, PAD_Y * 2 + maxRows * ROW_GAP);
    return { positions, width, height };
  }, [visibleNodes]);

  const visibleIds = useMemo(() => new Set(visibleNodes.map((n) => n.id)), [visibleNodes]);
  const visibleEdges = useMemo(
    () =>
      (graph?.edges ?? []).filter(
        (e) => visibleIds.has(e.source) && visibleIds.has(e.target),
      ),
    [graph, visibleIds],
  );

  const selectedNode =
    visibleNodes.find((n) => n.id === selectedId) ??
    graph?.nodes.find((n) => n.id === selectedId) ??
    null;
  const connectedEdges = useMemo(() => {
    if (!selectedId) return [];
    return visibleEdges.filter((e) => e.source === selectedId || e.target === selectedId);
  }, [visibleEdges, selectedId]);

  const labelOf = useCallback(
    (id: string) => {
      const node = graph?.nodes.find((n) => n.id === id);
      if (!node) return id;
      return node.sublabel ? `${node.label} (${node.sublabel})` : node.label;
    },
    [graph],
  );

  const counts = useMemo(() => {
    const map: Record<string, number> = {};
    for (const node of graph?.nodes ?? []) {
      map[node.kind] = (map[node.kind] ?? 0) + 1;
    }
    return map;
  }, [graph]);

  function toggleKind(kind: string) {
    setHiddenKinds((prev) => {
      const next = new Set(prev);
      if (next.has(kind)) next.delete(kind);
      else next.add(kind);
      return next;
    });
  }

  return (
    <div className="flex min-h-0 flex-1">
      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto p-4 text-xs">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="text-base font-medium text-slate-200">架构视图</div>
            <div className="mt-0.5 text-slate-500">
              云资源 · 主机 · 注册中心服务的关联拓扑
              {graph
                ? `（${graph.nodes.length} 节点 / ${graph.edges.length} 条关系）`
                : ""}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="flex items-center gap-1.5">
              <span className="text-[11px] text-slate-500">云账号筛选</span>
              <select
                value={accountFilter}
                onChange={(e) => {
                  setAccountFilter(e.target.value);
                  setSelectedId(null);
                }}
                className="rounded border border-ink-600 bg-ink-800 px-2 py-1 text-[11px] text-slate-200 outline-none focus:border-sky-500"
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
            <button
              onClick={load}
              disabled={busy}
              className="rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500 disabled:opacity-50"
            >
              {busy ? "加载中…" : "刷新"}
            </button>
          </div>
        </div>

        {error && (
          <div className="mb-3 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
            {error}
          </div>
        )}

        <div className="mb-2 flex flex-wrap items-center gap-1.5">
          {KIND_ORDER.filter((kind) => (counts[kind] ?? 0) > 0).map((kind) => {
            const hidden = hiddenKinds.has(kind);
            const color = KIND_COLOR[kind];
            return (
              <button
                key={kind}
                onClick={() => toggleKind(kind)}
                className={`rounded border px-2 py-1 text-[11px] ${
                  hidden
                    ? "border-ink-700 text-slate-600 line-through"
                    : "border-ink-600 text-slate-300 hover:bg-ink-800"
                }`}
                title={hidden ? "点击显示" : "点击隐藏"}
              >
                <span
                  className="mr-1 inline-block h-2 w-2 rounded-full"
                  style={{ backgroundColor: color?.stroke ?? "#94a3b8" }}
                />
                {KIND_LABEL[kind] ?? kind} ({counts[kind] ?? 0})
              </button>
            );
          })}
        </div>

        <div className="mb-2 flex flex-wrap gap-3 text-[10px] text-slate-500">
          {Object.entries(EDGE_COLOR)
            .filter(([kind]) =>
              visibleEdges.some((e) => e.kind === kind),
            )
            .map(([kind, color]) => (
              <span key={kind} className="flex items-center gap-1">
                <span
                  className="inline-block h-0.5 w-5"
                  style={{ backgroundColor: color }}
                />
                {EDGE_LABEL[kind] ?? kind}
              </span>
            ))}
        </div>

        {graph && visibleNodes.length === 0 && (
          <div className="rounded border border-ink-700 bg-ink-900 p-8 text-center text-slate-500">
            {graph.nodes.length === 0
              ? "暂无架构数据：请先在「工作台」添加主机、在「云平台」同步资源，或在「注册中心」同步服务。"
              : "当前筛选条件下没有节点，请调整云账号或分类筛选。"}
          </div>
        )}

        {graph && visibleNodes.length > 0 && (
          <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
            <svg width={layout.width} height={layout.height} className="block">
              {visibleEdges.map((edge) => {
                const s = layout.positions.get(edge.source);
                const t = layout.positions.get(edge.target);
                if (!s || !t) return null;
                const sx = s.x + CARD_W;
                const sy = s.y + CARD_H / 2;
                const tx = t.x;
                const ty = t.y + CARD_H / 2;
                const dx = Math.max(36, Math.abs(tx - sx) / 2);
                const d =
                  tx >= sx
                    ? `M ${sx} ${sy} C ${sx + dx} ${sy}, ${tx - dx} ${ty}, ${tx} ${ty}`
                    : `M ${sx} ${sy} C ${sx + dx} ${sy}, ${sx + dx} ${ty}, ${tx} ${ty}`;
                const color = EDGE_COLOR[edge.kind] ?? "#64748b";
                return (
                  <g key={`${edge.source}-${edge.target}-${edge.kind}`}>
                    <path
                      d={d}
                      fill="none"
                      stroke={color}
                      strokeWidth={1.5}
                      opacity={0.75}
                    />
                    <circle cx={tx} cy={ty} r={2.5} fill={color} />
                    <title>
                      {`${edge.kind}: ${labelOf(edge.source)} → ${labelOf(edge.target)}${
                        edge.label ? ` (${edge.label})` : ""
                      }`}
                    </title>
                  </g>
                );
              })}
              {visibleNodes.map((node) => {
                const pos = layout.positions.get(node.id);
                if (!pos) return null;
                const color = KIND_COLOR[node.kind] ?? {
                  fill: "#1e293b",
                  stroke: "#94a3b8",
                  text: "#e2e8f0",
                };
                const selected = node.id === selectedId;
                return (
                  <g
                    key={node.id}
                    transform={`translate(${pos.x}, ${pos.y})`}
                    className="cursor-pointer"
                    onClick={() => setSelectedId(selected ? null : node.id)}
                  >
                    <rect
                      width={CARD_W}
                      height={CARD_H}
                      rx={6}
                      fill={color.fill}
                      stroke={selected ? "#f8fafc" : color.stroke}
                      strokeWidth={selected ? 2 : 1}
                    />
                    <rect width={4} height={CARD_H} rx={2} fill={color.stroke} />
                    <text
                      x={12}
                      y={18}
                      fontSize={12}
                      fill={color.text}
                      fontWeight={600}
                    >
                      {truncate(node.label, 26)}
                    </text>
                    <text x={12} y={34} fontSize={10} fill="#94a3b8">
                      {truncate(
                        node.sublabel ??
                          KIND_LABEL[node.kind] ??
                          node.kind,
                        28,
                      )}
                    </text>
                  </g>
                );
              })}
            </svg>
          </div>
        )}
      </main>

      {selectedNode && (
        <aside className="w-80 shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs">
          <div className="mb-2 flex items-center justify-between">
            <span className="font-medium text-slate-300">节点详情</span>
            <button
              onClick={() => setSelectedId(null)}
              className="text-slate-400 hover:text-slate-200"
            >
              关闭
            </button>
          </div>
          <div className="rounded border border-ink-700 bg-ink-950 p-2">
            <div className="text-sm font-medium text-slate-100">
              {selectedNode.label}
            </div>
            {selectedNode.sublabel && (
              <div className="mt-0.5 break-all text-slate-400">
                {selectedNode.sublabel}
              </div>
            )}
            <div className="mt-1 text-[10px] text-sky-300">
              {KIND_LABEL[selectedNode.kind] ?? selectedNode.kind}
            </div>
          </div>
          {Object.keys(selectedNode.meta).length > 0 && (
            <div className="mt-3">
              <div className="mb-1 text-[11px] text-slate-400">属性</div>
              <table className="w-full text-[11px]">
                <tbody>
                  {Object.entries(selectedNode.meta).map(([key, value]) => (
                    <tr key={key} className="border-t border-ink-800 align-top">
                      <td className="w-24 py-1 pr-1 text-slate-500">{key}</td>
                      <td className="break-all py-1 text-slate-300">{value}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {connectedEdges.length > 0 && (
            <div className="mt-3">
              <div className="mb-1 text-[11px] text-slate-400">
                关联关系（{connectedEdges.length}）
              </div>
              <ul className="space-y-1">
                {connectedEdges.map((edge, index) => {
                  const outgoing = edge.source === selectedNode.id;
                  const otherId = outgoing ? edge.target : edge.source;
                  return (
                    <li
                      key={`${edge.source}-${edge.target}-${edge.kind}-${index}`}
                      className="rounded border border-ink-700 bg-ink-950 p-1.5"
                    >
                      <div
                        className="text-[10px]"
                        style={{
                          color: EDGE_COLOR[edge.kind] ?? "#94a3b8",
                        }}
                      >
                        {outgoing ? "→" : "←"}{" "}
                        {EDGE_LABEL[edge.kind] ?? edge.kind}
                        {edge.label ? ` · ${edge.label}` : ""}
                      </div>
                      <button
                        className="mt-0.5 w-full break-all text-left text-slate-300 hover:text-sky-300"
                        onClick={() => setSelectedId(otherId)}
                      >
                        {labelOf(otherId)}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
          <div className="mt-3 text-[10px] text-slate-600">
            关联规则：云账号作为筛选条件作用于所有云资源；云实例按公网/内网 IP
            或名称匹配主机；EVS/EIP/HSS/ELB/RDS/DCS/RocketMQ
            按挂载、绑定、网络及证书引用自动连线；服务实例按 IP 匹配主机。
          </div>
        </aside>
      )}
    </div>
  );
}

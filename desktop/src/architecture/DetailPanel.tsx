import {
  EDGE_COLOR,
  EDGE_LABEL,
  META_LABEL,
  nodeKindLabel,
} from "./constants";
import { NodeIcon, iconTone } from "./icons";
import type {
  NodeMetricSample,
  TopologyEdge,
  TopologyNode,
  TopologyTraffic,
} from "./types";
import { MiniMeter, StatusDot, TrafficNumbers } from "./ui";
import { displayNamespace, formatBps, formatKb } from "../lib/format";

export interface NodeDetailPanelProps {
  selectedNode: TopologyNode;
  selectedMetrics: NodeMetricSample | null;
  selectedServices: TopologyNode[];
  connectedTraffic: TopologyTraffic[];
  connectedEdges: TopologyEdge[];
  labelOf: (id: string) => string;
  onSelect: (id: string) => void;
  onClose: () => void;
}

export function NodeDetailPanel({
  selectedNode,
  selectedMetrics,
  selectedServices,
  connectedTraffic,
  connectedEdges,
  labelOf,
  onSelect,
  onClose,
}: NodeDetailPanelProps) {
  return (
<aside className="absolute right-3 top-14 z-40 w-80 overflow-y-auto rounded-lg border border-ink-600 bg-ink-900/95 p-3 text-xs shadow-2xl backdrop-blur-sm" style={{ maxHeight: "calc(100% - 190px)" }}>
  <div className="mb-2 flex items-center justify-between">
    <span className="font-medium text-slate-300">节点详情</span>
    <button
      onClick={onClose}
      className="text-slate-400 hover:text-slate-200"
    >
      关闭
    </button>
  </div>
  <div className="rounded border border-ink-700 bg-ink-950 p-2">
    <div className="flex items-start gap-2">
      <div
        className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-ink-600"
        style={{
          backgroundColor: iconTone(selectedNode).bg,
          color: iconTone(selectedNode).fg,
        }}
      >
        <NodeIcon kind={selectedNode.kind} size={18} />
      </div>
      <div className="min-w-0">
        <div className="break-all text-sm font-medium text-slate-100">
          {selectedNode.label}
        </div>
        {selectedNode.sublabel && (
          <div className="mt-0.5 break-all text-slate-400">
            {selectedNode.sublabel}
          </div>
        )}
        <div className="mt-1 text-[10px] text-sky-300">
          {nodeKindLabel(selectedNode.kind)}
        </div>
      </div>
    </div>
  </div>
  
  {selectedNode.kind === "host" && (
    <div className="mt-3 rounded border border-emerald-800/60 bg-emerald-950/20 p-2">
      <div className="mb-1.5 flex items-center justify-between text-[11px]">
        <span className="text-emerald-300">SSH 内部信息（仅 SSH 可获取）</span>
        <span className="text-[10px] text-slate-500">
          {selectedMetrics?.source === "host-ssh"
            ? `host-ssh · ${new Date(selectedMetrics.collected_at).toLocaleTimeString()}`
            : "未采集"}
        </span>
      </div>
      {selectedMetrics?.source === "host-ssh" ? (
        <>
          <div className="mb-2 flex gap-3">
            <MiniMeter label="CPU" value={selectedMetrics.cpu_percent} />
            <MiniMeter label="内存" value={selectedMetrics.memory_percent} />
          </div>
          <div className="space-y-1 text-[10px] text-slate-400">
            <div className="flex justify-between gap-2">
              <span>内存用量（/proc/meminfo）</span>
              <span className="font-mono text-slate-200">
                {formatKb(selectedMetrics.memory_used_kb)} /{" "}
                {formatKb(selectedMetrics.memory_total_kb)}
              </span>
            </div>
            <div className="flex justify-between gap-2">
              <span>连接句柄（ss）</span>
              <span className="font-mono text-slate-200">
                {selectedMetrics.connections ?? "—"}
              </span>
            </div>
            <div className="flex justify-between gap-2">
              <span>磁盘 IO（/proc/diskstats）</span>
              <span className="font-mono text-slate-200">
                读 {formatBps(selectedMetrics.disk_read_bps)} / 写{" "}
                {formatBps(selectedMetrics.disk_write_bps)}
              </span>
            </div>
            <div className="flex justify-between gap-2">
              <span>网络吞吐（/proc/net/dev）</span>
              <span className="font-mono text-slate-200">
                ↓ {formatBps(selectedMetrics.net_rx_bps)} / ↑{" "}
                {formatBps(selectedMetrics.net_tx_bps)}
              </span>
            </div>
          </div>
        </>
      ) : (
        <div className="text-[10px] text-slate-500">
          未获取到服务器内部快照：SSH 不可达、未配置凭据、被策略跳过或尚未采集；可点击「刷新指标/流量」重试。
        </div>
      )}
    </div>
  )}
  
  {selectedMetrics && selectedNode.kind !== "host" && (
    <div className="mt-3 rounded border border-ink-700 bg-ink-950 p-2">
      <div className="mb-1.5 flex items-center justify-between text-[11px]">
        <span className="text-slate-400">实时指标</span>
        <span className="text-[10px] text-slate-600">
          {selectedMetrics.source} ·{" "}
          {new Date(selectedMetrics.collected_at).toLocaleTimeString()}
        </span>
      </div>
      <div className="mb-2 flex gap-3">
        <MiniMeter label="CPU" value={selectedMetrics.cpu_percent} />
        <MiniMeter label="内存" value={selectedMetrics.memory_percent} />
      </div>
      <div className="space-y-1 text-[10px] text-slate-400">
        <div className="flex justify-between">
          <span>连接句柄</span>
          <span className="font-mono text-slate-200">
            {selectedMetrics.connections ?? "—"}
          </span>
        </div>
        <div className="flex justify-between">
          <span>磁盘 IO</span>
          <span className="font-mono text-slate-200">
            读 {formatBps(selectedMetrics.disk_read_bps)} / 写{" "}
            {formatBps(selectedMetrics.disk_write_bps)}
          </span>
        </div>
        <div className="flex justify-between">
          <span>网络吞吐</span>
          <span className="font-mono text-slate-200">
            ↓ {formatBps(selectedMetrics.net_rx_bps)} / ↑{" "}
            {formatBps(selectedMetrics.net_tx_bps)}
          </span>
        </div>
        {selectedMetrics.memory_total_kb && (
          <div className="flex justify-between">
            <span>内存用量</span>
            <span className="font-mono text-slate-200">
              {formatKb(selectedMetrics.memory_used_kb)} /{" "}
              {formatKb(selectedMetrics.memory_total_kb)}
            </span>
          </div>
        )}
      </div>
    </div>
  )}
  
  {selectedServices.length > 0 && (
    <div className="mt-3">
      <div className="mb-1 text-[11px] text-slate-400">
        Nacos 注册服务（{selectedServices.length}）
      </div>
      <ul className="space-y-1">
        {selectedServices.map((svc) => (
          <li
            key={svc.id}
            className="rounded border border-ink-700 bg-ink-950 p-1.5"
          >
            <button
              className="flex w-full items-center justify-between gap-2 text-left"
              onClick={() => onSelect(svc.id)}
            >
              <span className="flex items-center gap-1.5 text-slate-200">
                <StatusDot ok={svc.meta.healthy === "true"} />
                {svc.meta.service}:{svc.label.split(":").pop() ?? ""}
              </span>
              <span className="text-[10px] text-slate-500">
                {displayNamespace(svc.meta.namespace ?? "")} · {svc.meta.group}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  )}
  
  {connectedTraffic.length > 0 && (
    <div className="mt-3">
      <div className="mb-1 text-[11px] text-slate-400">
        实时流量（{connectedTraffic.length}）
      </div>
      <ul className="space-y-1">
        {connectedTraffic.map((flow, index) => {
          const outgoing = flow.source === selectedNode.id;
          const otherId = outgoing ? flow.target : flow.source;
          return (
            <li
              key={`${flow.source}-${flow.target}-${index}`}
              className="rounded border border-ink-700 bg-ink-950 p-1.5"
            >
              <div
                className="text-[10px]"
                style={{ color: EDGE_COLOR[flow.kind] ?? "#94a3b8" }}
              >
                {outgoing ? "→" : "←"} {EDGE_LABEL[flow.kind] ?? flow.kind}
                {flow.label ? ` · ${flow.label}` : ""}
              </div>
              <button
                className="mt-0.5 block w-full break-all text-left text-slate-300 hover:text-sky-300"
                onClick={() => onSelect(otherId)}
              >
                {labelOf(otherId)}
              </button>
              <div className="mt-0.5 text-[10px] text-slate-500">
                <TrafficNumbers traffic={flow} />
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  )}
  
  {Object.keys(selectedNode.meta).length > 0 && (
    <div className="mt-3">
      <div className="mb-1 text-[11px] text-slate-400">属性</div>
      <table className="w-full text-[11px]">
        <tbody>
          {Object.entries(selectedNode.meta).map(([key, value]) => (
            <tr key={key} className="border-t border-ink-800 align-top">
              <td className="w-24 py-1 pr-1 text-slate-500">
                {META_LABEL[key] ?? key}
              </td>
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
                style={{ color: EDGE_COLOR[edge.kind] ?? "#94a3b8" }}
              >
                {outgoing ? "→" : "←"} {EDGE_LABEL[edge.kind] ?? edge.kind}
                {edge.label ? ` · ${edge.label}` : ""}
              </div>
              <button
                className="mt-0.5 w-full break-all text-left text-slate-300 hover:text-sky-300"
                onClick={() => onSelect(otherId)}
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
    映射规则：单页纵向流向自上而下为 公网入口 → VPC/子网/ECS/公共服务·中间件 →
    注册配置中心 / 其他 VPC / 存储与安全，区域按元素数量从上到下排列；EIP、带宽、EVS、HSS、监听器、安全组、Redis
    节点、Nacos
    服务实例作为可点击标签挂载在卡片上（点击标签直接查看该资源详情），SSL
    证书作为公网入口标签；ECS 卡片上的 SSH 标签表示与关联主机的 SSH
    连通状态，点击查看仅能通过 SSH 获取的服务器内部信息（/proc 内存与 CPU、ss
    连接、磁盘 IO、网络吞吐）；KMS 密钥、SSH 密钥对与运维主机卡片不在画布中单独展示；实例间与实例→中间件流量来自可
    SSH 主机的 TCP 套接字采样（动画连线）；CPU/内存/连接/IO/网络指标来自云监控（华为云
    Cloud Eye）与主机 SSH 快照。
  </div>
</aside>
  );
}

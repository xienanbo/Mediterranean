import { memo } from "react";
import { KIND_COLOR, nodeKindLabel } from "./constants";
import { NodeIcon, iconTone, providerBadge } from "./icons";
import type { LayoutResult, NodePlacement } from "./layout";
import type { NodeMetricSample, RegistryConfig, TopologyNode } from "./types";
import { Badge, MiniMeter, StatusDot } from "./ui";
import { displayNamespace, formatBps } from "../lib/format";

// ---------------------------------------------------------------------------
// Node card renderer
// ---------------------------------------------------------------------------

export const NodeCard = memo(function NodeCard({
  node,
  placement,
  selected,
  layout,
  metrics,
  hostMetrics,
  configs,
  onSelectNode,
}: {
  node: TopologyNode;
  placement: NodePlacement;
  selected: boolean;
  layout: LayoutResult;
  metrics: NodeMetricSample | null;
  hostMetrics: NodeMetricSample | null;
  configs: RegistryConfig[];
  onSelectNode: (id: string) => void;
}) {
  const { x, y, w, h, variant } = placement;
  const color = KIND_COLOR[node.kind] ?? { fill: "#1e293b", stroke: "#94a3b8", text: "#e2e8f0" };
  const tone = iconTone(node);
  const provider = providerBadge(node);
  const baseClass = `absolute z-20 cursor-pointer overflow-hidden rounded-xl border bg-ink-900/95 shadow-lg transition-shadow hover:shadow-xl ${
    selected ? "border-slate-100 ring-1 ring-sky-400/70" : "border-ink-600"
  }`;
  const style: React.CSSProperties = { left: x, top: y, width: w, height: h };
  const handleClick = (event: React.MouseEvent) => {
    event.stopPropagation();
    onSelectNode(node.id);
  };

  if (variant === "server") {
    const eips = layout.embedded.eipByTarget.get(node.id) ?? [];
    const evs = layout.embedded.evsByServer.get(node.id) ?? [];
    const hss = layout.embedded.hssByServer.get(node.id) ?? [];
    const services = layout.embedded.servicesByServer.get(node.id) ?? [];
    const healthyCount = services.filter((s) => s.meta.healthy === "true").length;
    const statusOk = !/stop|error|fail/i.test(node.meta.status ?? "");
    const diskTotal = evs.reduce((sum, disk) => {
      const match = /\d+(\.\d+)?/.exec(disk.meta.size ?? "");
      return sum + (match ? Number(match[0]) : 0);
    }, 0);
    const sshHost = layout.embedded.hostByServer.get(node.id) ?? null;
    const sshConnected = !!sshHost && hostMetrics?.source === "host-ssh";
    const sshBadgeClass = sshConnected
      ? "border-emerald-700/70 bg-emerald-950/50 text-emerald-200 hover:border-emerald-400"
      : sshHost
        ? "border-rose-800/70 bg-rose-950/40 text-rose-300 hover:border-rose-400"
        : "border-ink-600 bg-ink-950/60 text-slate-500";
    const sshTitle = sshHost
      ? `SSH ${sshConnected ? "已连通" : "未连通"} · ${sshHost.meta.username}@${sshHost.meta.address}:${sshHost.meta.port} · 点击查看 SSH 内部信息`
      : "未关联 SSH 主机";
    return (
      <div
        className={`${baseClass} flex flex-col`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div className="flex items-center gap-2 px-2.5 pt-2">
          <div
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: tone.bg, color: tone.fg }}
          >
            <NodeIcon kind={node.kind} size={18} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="min-w-0 flex-1 truncate text-[12px] font-semibold text-slate-100" title={node.label}>
                {node.label}
              </span>
              {sshHost ? (
                <button
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectNode(sshHost.id);
                  }}
                  title={sshTitle}
                  className={`inline-flex shrink-0 items-center gap-1 rounded border px-1.5 py-0.5 text-[9px] ${sshBadgeClass}`}
                >
                  <StatusDot ok={sshConnected} />
                  SSH
                </button>
              ) : (
                <span
                  title={sshTitle}
                  className={`inline-flex shrink-0 items-center gap-1 rounded border px-1.5 py-0.5 text-[9px] ${sshBadgeClass}`}
                >
                  <StatusDot ok={false} />
                  SSH
                </span>
              )}
              <span className="inline-flex shrink-0 items-center gap-1 rounded bg-ink-950/70 px-1.5 py-0.5 text-[9px] text-slate-300">
                <StatusDot ok={statusOk} />
                {node.meta.status ?? "-"}
              </span>
            </div>
            <div className="mt-0.5 flex items-center gap-1.5 truncate text-[9px] text-slate-400">
              {provider && (
                <span className="rounded bg-rose-950/60 px-1 py-0.5 text-[8px] font-semibold tracking-wide text-rose-300">
                  {provider}
                </span>
              )}
              <span className="truncate">
                {node.meta.instance_type ?? "-"} · {node.meta.os_name ?? "Linux"}
              </span>
            </div>
          </div>
        </div>

        <div className="mt-1.5 flex items-center gap-1.5 px-2.5 text-[10px] text-slate-300">
          <span
            className="font-mono text-slate-400"
            title="私网 IP（属于当前 ECS，点击卡片查看 ECS 详情）"
          >
            {node.meta.private_ip ?? "-"}
          </span>
          {eips.length > 0 ? (
            eips.slice(0, 2).map((eip) => {
              const bw = layout.embedded.bandwidthByEip.get(eip.id);
              return (
                <button
                  key={eip.id}
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectNode(eip.id);
                  }}
                  className="inline-flex items-center gap-1 rounded border border-amber-800/70 bg-amber-950/40 px-1.5 py-0.5 text-[9px] text-amber-200 hover:border-amber-400"
                  title={`EIP ${eip.meta.public_ip ?? eip.label}${bw ? ` · 带宽 ${bw.meta.size ?? ""}` : ""} · 点击查看 IP 详情`}
                >
                  <span style={{ color: "#fbbf24" }}>
                    <NodeIcon kind="cloud_eip" size={10} />
                  </span>
                  {eip.meta.public_ip ?? eip.label}
                  {bw && <span className="text-amber-400/80">{bw.meta.size ?? ""}</span>}
                </button>
              );
            })
          ) : (
            <span className="text-slate-600">无公网 IP</span>
          )}
        </div>

        <div className="mt-1 flex items-center gap-1.5 px-2.5 text-[9px] text-slate-400">
          <span style={{ color: "#38bdf8" }}>
            <NodeIcon kind="cloud_evs" size={11} />
          </span>
          {evs.length > 0 ? (
            <>
              {evs.slice(0, 2).map((disk) => (
                <button
                  key={disk.id}
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectNode(disk.id);
                  }}
                  className="inline-flex items-center gap-1 rounded border border-sky-900/60 bg-sky-950/30 px-1.5 py-0.5 text-[9px] text-sky-200 hover:border-sky-400"
                  title={`${disk.label} · ${disk.meta.size ?? ""} ${disk.meta.volume_type ?? ""} · 点击查看云硬盘详情`}
                >
                  {disk.meta.size ?? disk.label}
                </button>
              ))}
              {evs.length > 2 && (
                <span className="text-slate-500">+{evs.length - 2} 盘 · {diskTotal}G</span>
              )}
            </>
          ) : (
            <span className="text-slate-600">无云硬盘</span>
          )}
          {hss.length > 0 && (
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                onSelectNode(hss[0].id);
              }}
              className="ml-auto inline-flex items-center gap-1 rounded border border-rose-900/70 bg-rose-950/40 px-1.5 py-0.5 text-[9px] text-rose-200 hover:border-rose-400"
              title={`HSS ${hss[0].meta.agent_status ?? ""}${hss[0].meta.vulnerability ? ` · 漏洞 ${hss[0].meta.vulnerability}` : ""} · 点击查看 HSS 详情`}
            >
              <NodeIcon kind="cloud_hss_host" size={10} />
              HSS {hss[0].meta.agent_status ?? ""}
            </button>
          )}
        </div>

        <div className="mt-1.5 flex items-center gap-1 overflow-hidden px-2.5">
          <span className="shrink-0 text-[9px] font-medium text-violet-300">
            Nacos
          </span>
          {services.length > 0 ? (
            <>
              <div className="flex min-w-0 flex-1 items-center gap-1 overflow-hidden whitespace-nowrap">
                {services.slice(0, 4).map((svc) => (
                  <button
                    key={svc.id}
                    type="button"
                    onClick={(event) => {
                      event.stopPropagation();
                      onSelectNode(svc.id);
                    }}
                    title={`${svc.meta.service} ${svc.label} (${displayNamespace(svc.meta.namespace ?? "")}/${svc.meta.group}) ${
                      svc.meta.healthy === "true" ? "健康" : "异常"
                    } · 点击查看服务实例详情`}
                    className="inline-flex shrink-0 items-center gap-1 rounded border border-violet-900/60 bg-violet-950/30 px-1.5 py-0.5 text-[9px] text-violet-200 hover:border-violet-400"
                  >
                    <StatusDot ok={svc.meta.healthy === "true"} />
                    {svc.meta.service}:{svc.label.split(":").pop()}
                  </button>
                ))}
                {services.length > 4 && (
                  <span className="shrink-0 text-[9px] text-slate-500">
                    +{services.length - 4}
                  </span>
                )}
              </div>
              <span className="shrink-0 text-[9px] text-slate-500">
                {healthyCount}/{services.length} 健康
              </span>
            </>
          ) : (
            <span className="text-[9px] text-slate-600">未注册服务</span>
          )}
        </div>

        <div className="mt-auto border-t border-ink-700/70 px-2.5 pb-2 pt-1.5">
          {metrics ? (
            <>
              <div className="flex gap-3">
                <MiniMeter label="CPU" value={metrics.cpu_percent} />
                <MiniMeter label="内存" value={metrics.memory_percent} />
              </div>
              <div className="mt-1 flex items-center justify-between text-[9px] text-slate-400">
                <span title="连接句柄（ECS 网络连接数）">
                  连接 <span className="font-mono text-slate-200">{metrics.connections ?? "—"}</span>
                </span>
                <span title={`磁盘 读 ${formatBps(metrics.disk_read_bps)} / 写 ${formatBps(metrics.disk_write_bps)}`}>
                  IO <span className="font-mono text-slate-200">{formatBps((metrics.disk_read_bps ?? 0) + (metrics.disk_write_bps ?? 0))}</span>
                </span>
                <span title={`网络 入 ${formatBps(metrics.net_rx_bps)} / 出 ${formatBps(metrics.net_tx_bps)}`}>
                  <span className="font-mono text-slate-200">
                    ↓{formatBps(metrics.net_rx_bps)} ↑{formatBps(metrics.net_tx_bps)}
                  </span>
                </span>
              </div>
            </>
          ) : (
            <div className="flex h-[30px] items-center justify-between text-[9px] text-slate-500">
              <span>指标未采集</span>
              <span className="font-mono">{node.meta.instance_id?.slice(0, 8) ?? ""}</span>
            </div>
          )}
        </div>
      </div>
    );
  }

  if (variant === "elb") {
    const listeners = layout.embedded.listenersByElb.get(node.id) ?? [];
    const eips = layout.embedded.eipByTarget.get(node.id) ?? [];
    return (
      <div
        className={`${baseClass} p-2.5`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div className="flex items-center gap-2">
          <div
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: tone.bg, color: tone.fg }}
          >
            <NodeIcon kind={node.kind} size={16} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[11px] font-semibold text-slate-100">
                {node.label}
              </span>
              <span className="ml-auto inline-flex items-center gap-1 text-[9px] text-slate-300">
                <StatusDot ok={!node.meta.operating_status || /online|active/i.test(node.meta.operating_status)} />
                {node.meta.operating_status ?? node.meta.provisioning_status ?? "ONLINE"}
              </span>
            </div>
            <div className="mt-0.5 font-mono text-[9px] text-slate-400">
              VIP {node.meta.vip_address ?? node.sublabel ?? "-"}
            </div>
          </div>
        </div>
        {eips.length > 0 && (
          <div className="mt-1 flex flex-wrap gap-1">
            {eips.map((eip) => {
              const bw = layout.embedded.bandwidthByEip.get(eip.id);
              return (
                <button
                  key={eip.id}
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    onSelectNode(eip.id);
                  }}
                  title={`EIP ${eip.meta.public_ip ?? eip.label}${
                    bw ? ` · 带宽 ${bw.meta.size ?? ""}` : ""
                  } · 点击查看 IP 详情`}
                  className="inline-flex items-center gap-1 rounded border border-amber-800/70 bg-amber-950/40 px-1.5 py-0.5 text-[9px] text-amber-200 hover:border-amber-400"
                >
                  EIP {eip.meta.public_ip ?? eip.label}
                  {bw && <span className="text-amber-400/80">{bw.meta.size ?? ""}</span>}
                </button>
              );
            })}
          </div>
        )}
        <div className="mt-1.5 flex flex-wrap gap-1">
          {listeners.length === 0 && (
            <span className="text-[9px] text-slate-500">无监听器</span>
          )}
          {listeners.map((listener) => {
            const certs = layout.embedded.certsByListener.get(listener.id) ?? [];
            return (
              <button
                key={listener.id}
                type="button"
                onClick={(event) => {
                  event.stopPropagation();
                  onSelectNode(listener.id);
                }}
                title={`${listener.meta.protocol ?? ""}:${listener.meta.protocol_port ?? ""}${
                  certs.length > 0 ? ` · 证书 ${certs.map((c) => c.label).join(", ")}` : ""
                } · 点击查看监听器详情`}
                className="inline-flex items-center gap-1 rounded border border-indigo-800/70 bg-indigo-950/40 px-1.5 py-0.5 font-mono text-[9px] text-indigo-200 hover:border-indigo-400"
              >
                {certs.length > 0 && <span style={{ color: "#d8b4fe" }}>🔒</span>}
                {listener.meta.protocol ?? "TCP"}:{listener.meta.protocol_port ?? "?"}
              </button>
            );
          })}
        </div>
      </div>
    );
  }

  if (variant === "tool") {
    const sgs = layout.embedded.sgByTool.get(node.id) ?? [];
    const dcsNodes = layout.embedded.dcsNodesByDcs.get(node.id) ?? [];
    return (
      <div
        className={`${baseClass} flex flex-col p-2.5`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div className="flex items-center gap-2">
          <div
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: tone.bg, color: tone.fg }}
          >
            <NodeIcon kind={node.kind} size={18} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[11px] font-semibold text-slate-100" title={node.label}>
                {node.label}
              </span>
              <span className="ml-auto inline-flex items-center gap-1 text-[9px] text-slate-300">
                <StatusDot ok={!node.meta.status || /active|running/i.test(node.meta.status)} />
                {node.meta.status ?? "-"}
              </span>
            </div>
            <div className="mt-0.5 truncate text-[9px] text-slate-400">
              {nodeKindLabel(node.kind)} · {node.sublabel ?? "-"}
            </div>
          </div>
        </div>
        <div className="mt-1.5 space-y-1 text-[9px] text-slate-400">
          {node.kind === "cloud_rds" && (
            <>
              <div>
                引擎 <span className="text-slate-200">{node.meta.engine ?? "-"} {node.meta.engine_version ?? ""}</span>
                {node.meta.cpu && <span> · {node.meta.cpu}C {node.meta.mem ?? "?"}G</span>}
              </div>
              <div className="truncate font-mono">
                {node.meta.private_ips ?? "-"}:{node.meta.port ?? "3306"}
              </div>
            </>
          )}
          {node.kind === "cloud_dcs" && (
            <>
              <div>
                引擎 <span className="text-slate-200">{node.meta.engine ?? "Redis"} {node.meta.engine_version ?? ""}</span> · {node.meta.capacity ?? "-"}
              </div>
              <div className="truncate font-mono">
                {node.meta.ip ?? "-"}:{node.meta.port ?? "6379"}
              </div>
              {dcsNodes.length > 0 && (
                <div className="flex flex-wrap gap-1">
                  {dcsNodes.map((dcsNode) => (
                    <button
                      key={dcsNode.id}
                      type="button"
                      onClick={(event) => {
                        event.stopPropagation();
                        onSelectNode(dcsNode.id);
                      }}
                      title={`${dcsNode.label} · 点击查看 Redis 节点详情`}
                      className="rounded border border-pink-900/60 bg-pink-950/30 px-1.5 py-0.5 font-mono text-[9px] text-pink-200 hover:border-pink-400"
                    >
                      {dcsNode.label}
                    </button>
                  ))}
                </div>
              )}
            </>
          )}
          {node.kind === "cloud_rocketmq" && (
            <>
              <div>
                版本 <span className="text-slate-200">{node.meta.engine_version ?? "-"}</span> · Broker {node.meta.broker_num ?? "-"}
              </div>
              <div className="truncate">{node.meta.specification ?? "-"}</div>
            </>
          )}
          {node.kind === "cloud_smn_topic" && (
            <>
              <div>{node.meta.display_name ?? "-"}</div>
              <div className="truncate font-mono text-slate-500">{node.meta.topic_urn ?? "-"}</div>
            </>
          )}
        </div>
        {sgs.length > 0 && (
          <div className="mt-auto flex flex-wrap items-center gap-1 border-t border-ink-700/60 pt-1.5">
            <span className="text-[9px] text-rose-300/80">安全组</span>
            {sgs.map((sg) => (
              <button
                key={sg.id}
                type="button"
                onClick={(event) => {
                  event.stopPropagation();
                  onSelectNode(sg.id);
                }}
                title={`${sg.label} · 点击查看安全组详情`}
                className="rounded border border-rose-900/60 bg-rose-950/30 px-1.5 py-0.5 text-[9px] text-rose-200 hover:border-rose-400"
              >
                {sg.label}
              </button>
            ))}
          </div>
        )}
      </div>
    );
  }

  if (variant === "registry") {
    const services = layout.servicesByRegistry.get(node.id) ?? [];
    const registryId = node.id.startsWith("registry:")
      ? node.id.slice("registry:".length)
      : node.meta.registry_id ?? node.id;
    const registryConfigs = configs.filter((c) => c.registry_id === registryId);
    const namespaces = (node.meta.namespaces ?? "")
      .split(",")
      .map((ns) => ns.trim())
      .filter(Boolean);
    return (
      <div
        className={`${baseClass} flex flex-col p-2.5`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div className="flex items-center gap-2">
          <div
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: tone.bg, color: tone.fg }}
          >
            <NodeIcon kind={node.kind} size={18} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[11px] font-semibold text-slate-100">
                {node.label}
              </span>
              {provider && (
                <span className="ml-auto rounded bg-violet-950/60 px-1 py-0.5 text-[8px] font-semibold tracking-wide text-violet-300">
                  {provider}
                </span>
              )}
            </div>
            <div className="mt-0.5 truncate text-[9px] text-slate-400">
              {node.meta.server_url ?? ""}
            </div>
          </div>
        </div>
        <div className="mt-1.5 flex flex-wrap gap-1 text-[9px]">
          <Badge color="violet">服务 {services.length}</Badge>
          <Badge color="sky">配置 {registryConfigs.length}</Badge>
          {namespaces.map((ns) => (
            <Badge key={ns} color="slate">
              ns: {displayNamespace(ns)}
            </Badge>
          ))}
        </div>

        <div className="mt-1.5 border-t border-ink-700/60 pt-1">
          <div className="mb-1 text-[9px] font-medium text-sky-300/80">服务</div>
          {services.length === 0 ? (
            <div className="text-[9px] text-slate-600">暂无已同步服务</div>
          ) : (
            <div className="space-y-0.5">
              {services.map((svc) => {
                const total = Number(svc.meta.instance_count ?? "0");
                const healthy = Number(svc.meta.healthy_count ?? "0");
                return (
                  <button
                    key={svc.id}
                    type="button"
                    onClick={(event) => {
                      event.stopPropagation();
                      onSelectNode(svc.id);
                    }}
                    className="flex w-full items-center justify-between gap-2 rounded px-1 py-0.5 text-left hover:bg-ink-800"
                  >
                    <span className="min-w-0 truncate text-[10px] text-slate-200">
                      {svc.label}
                      <span className="ml-1 text-[9px] text-slate-500">
                        {svc.meta.group} · {displayNamespace(svc.meta.namespace ?? "")}
                      </span>
                    </span>
                    <span
                      className={`shrink-0 font-mono text-[9px] ${
                        healthy === total ? "text-emerald-300" : "text-amber-300"
                      }`}
                    >
                      {healthy}/{total}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="mt-1.5 border-t border-ink-700/60 pt-1">
          <div className="mb-1 text-[9px] font-medium text-sky-300/80">
            配置（{registryConfigs.length}）
          </div>
          {registryConfigs.length === 0 ? (
            <div className="text-[9px] text-slate-600">暂无已同步配置</div>
          ) : (
            <div className="space-y-0.5">
              {registryConfigs.slice(0, 6).map((config) => (
                <div
                  key={`${config.namespace}-${config.group}-${config.data_id}`}
                  className="flex items-center justify-between gap-2 text-[9px]"
                  title={`${config.data_id} · ${config.config_type} · ${displayNamespace(config.namespace)}/${config.group}`}
                >
                  <span className="truncate font-mono text-slate-300">
                    {config.data_id}
                  </span>
                  <span className="shrink-0 rounded bg-ink-800 px-1 text-[8px] text-sky-300">
                    {config.config_type || "text"}
                  </span>
                </div>
              ))}
              {registryConfigs.length > 6 && (
                <div className="text-[9px] text-slate-500">
                  +{registryConfigs.length - 6} 项配置（在「注册配置中心」查看）
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    );
  }

  if (variant === "host") {
    return (
      <div
        className={`${baseClass} p-2.5`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div className="flex items-center gap-2">
          <div
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
            style={{ backgroundColor: tone.bg, color: tone.fg }}
          >
            <NodeIcon kind="host" size={18} />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <span className="truncate text-[11px] font-semibold text-slate-100">
                {node.label}
              </span>
              <span className="ml-auto text-[9px] text-emerald-300">SSH</span>
            </div>
            <div className="mt-0.5 truncate font-mono text-[9px] text-slate-400">
              {node.meta.username}@{node.meta.address}:{node.meta.port}
            </div>
          </div>
        </div>
        <div className="mt-2">
          {metrics ? (
            <>
              <div className="flex gap-3">
                <MiniMeter label="CPU" value={metrics.cpu_percent} />
                <MiniMeter label="内存" value={metrics.memory_percent} />
              </div>
              <div className="mt-1 flex items-center justify-between text-[9px] text-slate-400">
                <span>连接 {metrics.connections ?? "—"}</span>
                <span>
                  IO {formatBps((metrics.disk_read_bps ?? 0) + (metrics.disk_write_bps ?? 0))}
                </span>
                <span>
                  ↓{formatBps(metrics.net_rx_bps)} ↑{formatBps(metrics.net_tx_bps)}
                </span>
              </div>
            </>
          ) : (
            <div className="text-[9px] text-slate-500">
              实时快照未采集（SSH 不可达或被策略跳过）
            </div>
          )}
        </div>
      </div>
    );
  }

  if (variant === "eip") {
    const bw = layout.embedded.bandwidthByEip.get(node.id);
    return (
      <div
        className={`${baseClass} flex items-center gap-2 px-2`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : "#b45309", background: "#231b10" }}
        onClick={handleClick}
      >
        <div
          className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md"
          style={{ backgroundColor: "#3a260f", color: "#fbbf24" }}
        >
          <NodeIcon kind="cloud_eip" size={13} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate font-mono text-[10px] font-medium text-amber-100">
            {node.meta.public_ip ?? node.label}
          </div>
          <div className="truncate text-[9px] text-slate-400">
            {node.meta.private_ip ?? "-"}
            {bw ? ` · ${bw.meta.size ?? ""}` : ""}
          </div>
        </div>
      </div>
    );
  }

  if (variant === "storage") {
    return (
      <div
        className={`${baseClass} flex items-center gap-2 px-2.5`}
        style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
        onClick={handleClick}
      >
        <div
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
          style={{ backgroundColor: tone.bg, color: tone.fg }}
        >
          <NodeIcon kind={node.kind} size={16} />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-[11px] font-medium text-slate-100">
              {node.label}
            </span>
            <span className="ml-auto shrink-0 text-[9px] text-slate-500">
              {nodeKindLabel(node.kind)}
            </span>
          </div>
          <div className="mt-0.5 truncate text-[9px] text-slate-400">
            {node.sublabel ?? node.meta.status ?? "-"}
            {node.kind === "cloud_obs_bucket" && node.meta.location
              ? ` · ${node.meta.location}`
              : ""}
          </div>
        </div>
      </div>
    );
  }

  // compact (unbound listener / eip / certificate)
  return (
    <div
      className={`${baseClass} flex items-center gap-2 px-2.5`}
      style={{ ...style, borderColor: selected ? "#f8fafc" : color.stroke, background: color.fill }}
      onClick={handleClick}
    >
      <div
        className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg"
        style={{ backgroundColor: tone.bg, color: tone.fg }}
      >
        <NodeIcon kind={node.kind} size={15} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="truncate text-[10px] font-medium text-slate-100">
          {node.label}
        </div>
        <div className="truncate text-[9px] text-slate-400">
          {node.sublabel ?? nodeKindLabel(node.kind)}
          {node.meta.status ? ` · ${node.meta.status}` : ""}
          {node.meta.expire_time ? ` · ${node.meta.expire_time}` : ""}
        </div>
      </div>
    </div>
  );
});

import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface CloudAccount {
  id: string;
  name: string;
  provider: string;
  regions: string[];
}

interface CloudInstance {
  provider: string;
  account_id: string;
  instance_id: string;
  name: string;
  region: string;
  zone: string | null;
  instance_type: string | null;
  status: string;
  public_ip: string | null;
  private_ip: string | null;
  os_name: string | null;
  tags: Record<string, string>;
  linked_host_id: string | null;
  linked_host_name: string | null;
  link_reason: string | null;
}

interface CloudResource {
  provider: string;
  account_id: string;
  resource_type: string;
  resource_id: string;
  name: string;
  region: string;
  status: string | null;
  data: Record<string, unknown>;
  fetched_at: string;
}

const PROVIDER_NAMES: Record<string, string> = {
  aliyun: "阿里云",
  huawei: "华为云",
  tencent: "腾讯云",
};

const RESOURCE_GROUPS: { type: string; label: string }[] = [
  { type: "evs", label: "云硬盘" },
  { type: "eip", label: "弹性公网 IP" },
  { type: "elb", label: "负载均衡" },
  { type: "listener", label: "监听器" },
  { type: "certificate", label: "SSL 证书" },
  { type: "hss_host", label: "HSS 主机" },
  { type: "rds", label: "RDS" },
  { type: "dcs", label: "Redis 实例" },
  { type: "dcs_node", label: "Redis 节点" },
  { type: "rocketmq", label: "RocketMQ" },
  { type: "smn_topic", label: "SMN 主题" },
  { type: "obs_bucket", label: "OBS 桶" },
  { type: "kms_key", label: "KMS 密钥" },
  { type: "keypair", label: "SSH 密钥对" },
  { type: "vpc", label: "VPC" },
  { type: "subnet", label: "子网" },
  { type: "security_group", label: "安全组" },
];

function strField(data: Record<string, unknown>, key: string): string {
  const value = data[key];
  if (value === null || value === undefined) return "-";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

function attachmentsOf(data: Record<string, unknown>): { server_id?: string; device?: string }[] {
  const raw = data.attachments;
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((item): item is Record<string, unknown> => typeof item === "object" && item !== null)
    .map((item) => ({
      server_id: typeof item.server_id === "string" ? item.server_id : undefined,
      device: typeof item.device === "string" ? item.device : undefined,
    }));
}

export default function AssetView() {
  const [accounts, setAccounts] = useState<CloudAccount[]>([]);
  const [accountId, setAccountId] = useState<string>("all");
  const [instances, setInstances] = useState<CloudInstance[]>([]);
  const [resources, setResources] = useState<CloudResource[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async (target: string) => {
    setBusy(true);
    setError(null);
    try {
      const accountRef = target === "all" ? null : target;
      const [inst, res] = await Promise.all([
        invoke<CloudInstance[]>("list_cloud_instances", { accountRef }),
        invoke<CloudResource[]>("list_cloud_resources", { accountRef }),
      ]);
      setInstances(inst);
      setResources(res);
      setSelectedId((current) =>
        current && inst.some((i) => i.instance_id === current) ? current : inst[0]?.instance_id ?? null,
      );
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const list = await invoke<CloudAccount[]>("list_cloud_accounts");
        setAccounts(list);
      } catch (err) {
        setError(String(err));
      }
      await load("all");
    })();
  }, [load]);

  const selected = instances.find((i) => i.instance_id === selectedId) ?? null;

  const byType = useMemo(() => {
    const map: Record<string, CloudResource[]> = {};
    for (const r of resources) {
      (map[r.resource_type] ??= []).push(r);
    }
    return map;
  }, [resources]);

  const selectedDisks = useMemo(() => {
    if (!selected) return [];
    return (byType.evs ?? []).filter((r) =>
      attachmentsOf(r.data).some((a) => a.server_id === selected.instance_id),
    );
  }, [byType, selected]);

  const selectedEips = useMemo(() => {
    if (!selected) return [];
    return (byType.eip ?? []).filter((r) => {
      const privateIp = strField(r.data, "private_ip_address");
      const publicIp = strField(r.data, "public_ip_address");
      return (
        (selected.private_ip && privateIp === selected.private_ip) ||
        (selected.public_ip && publicIp === selected.public_ip)
      );
    });
  }, [byType, selected]);

  const selectedHss = useMemo(() => {
    if (!selected) return [];
    return (byType.hss_host ?? []).filter((r) => {
      const rid = strField(r.data, "resource_id");
      const hid = strField(r.data, "host_id");
      const ip = strField(r.data, "private_ip");
      const pub = strField(r.data, "public_ip");
      return (
        rid === selected.instance_id ||
        hid === selected.instance_id ||
        (selected.private_ip && ip === selected.private_ip) ||
        (selected.public_ip && pub === selected.public_ip)
      );
    });
  }, [byType, selected]);

  return (
    <div className="flex min-h-0 flex-1 overflow-hidden">
      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto p-4 text-xs">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="text-base font-medium text-slate-200">主机资产</div>
            <div className="mt-0.5 text-slate-500">
              以 ECS 为中心查看挂载磁盘、EIP、HSS 防护与关联主机（数据来自「云平台」同步）
            </div>
          </div>
          <div className="flex items-center gap-2">
            <select
              value={accountId}
              onChange={(e) => {
                setAccountId(e.target.value);
                load(e.target.value);
              }}
              className="rounded border border-ink-600 bg-ink-800 px-2 py-1 text-[11px] text-slate-200 outline-none"
            >
              <option value="all">全部云账号</option>
              {accounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.name}（{PROVIDER_NAMES[a.provider] ?? a.provider}）
                </option>
              ))}
            </select>
            <button
              onClick={() => load(accountId)}
              disabled={busy}
              className="rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500 disabled:opacity-50"
            >
              {busy ? "刷新中…" : "刷新"}
            </button>
          </div>
        </div>

        {error && (
          <div className="mb-3 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
            {error}
          </div>
        )}

        <div className="mb-3 flex flex-wrap gap-1.5">
          <span className="rounded border border-sky-700 bg-sky-950/40 px-2 py-1 text-[11px] text-sky-300">
            ECS {instances.length}
          </span>
          {RESOURCE_GROUPS.map((g) => {
            const count = byType[g.type]?.length ?? 0;
            if (count === 0) return null;
            return (
              <span
                key={g.type}
                className="rounded border border-ink-700 bg-ink-900 px-2 py-1 text-[11px] text-slate-400"
              >
                {g.label} {count}
              </span>
            );
          })}
        </div>

        <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
          <table className="w-full text-left text-[11px]">
            <thead className="bg-ink-950 text-slate-500">
              <tr>
                <th className="px-2 py-1.5 font-normal">实例</th>
                <th className="px-2 py-1.5 font-normal">状态</th>
                <th className="px-2 py-1.5 font-normal">区域/可用区</th>
                <th className="px-2 py-1.5 font-normal">公网 IP</th>
                <th className="px-2 py-1.5 font-normal">私网 IP</th>
                <th className="px-2 py-1.5 font-normal">规格</th>
                <th className="px-2 py-1.5 font-normal">关联主机</th>
                <th className="px-2 py-1.5 font-normal">磁盘/EIP/HSS</th>
              </tr>
            </thead>
            <tbody>
              {instances.map((inst) => {
                const active = inst.instance_id === selectedId;
                const disks = (byType.evs ?? []).filter((r) =>
                  attachmentsOf(r.data).some((a) => a.server_id === inst.instance_id),
                ).length;
                const eips = (byType.eip ?? []).filter((r) => {
                  const pip = strField(r.data, "private_ip_address");
                  const pub = strField(r.data, "public_ip_address");
                  return (
                    (inst.private_ip && pip === inst.private_ip) ||
                    (inst.public_ip && pub === inst.public_ip)
                  );
                }).length;
                const hss = (byType.hss_host ?? []).some(
                  (r) =>
                    strField(r.data, "resource_id") === inst.instance_id ||
                    strField(r.data, "host_id") === inst.instance_id,
                );
                return (
                  <tr
                    key={`${inst.account_id}-${inst.instance_id}`}
                    onClick={() => setSelectedId(inst.instance_id)}
                    className={`cursor-pointer border-t border-ink-800 hover:bg-ink-800/60 ${
                      active ? "bg-sky-950/40" : ""
                    }`}
                  >
                    <td className="px-2 py-1.5">
                      <div className="font-medium text-slate-200">{inst.name}</div>
                      <div className="font-mono text-[10px] text-slate-500">
                        {inst.instance_id}
                      </div>
                    </td>
                    <td className="px-2 py-1.5 text-slate-300">{inst.status}</td>
                    <td className="px-2 py-1.5 text-slate-400">
                      {inst.region}
                      {inst.zone ? ` / ${inst.zone}` : ""}
                    </td>
                    <td className="px-2 py-1.5 font-mono text-slate-300">
                      {inst.public_ip ?? "-"}
                    </td>
                    <td className="px-2 py-1.5 font-mono text-slate-300">
                      {inst.private_ip ?? "-"}
                    </td>
                    <td className="px-2 py-1.5 text-slate-400">
                      {inst.instance_type ?? "-"}
                    </td>
                    <td className="px-2 py-1.5 text-emerald-300">
                      {inst.linked_host_name
                        ? `${inst.linked_host_name} (${inst.link_reason ?? ""})`
                        : "-"}
                    </td>
                    <td className="px-2 py-1.5 text-slate-400">
                      EVS {disks} · EIP {eips} · HSS {hss ? "有" : "-"}
                    </td>
                  </tr>
                );
              })}
              {instances.length === 0 && (
                <tr>
                  <td colSpan={8} className="px-3 py-6 text-center text-slate-500">
                    暂无 ECS 实例，请先在「云平台」同步。
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </main>

      {selected && (
        <aside className="w-[26rem] shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs">
          <div className="mb-2 flex items-center justify-between">
            <span className="font-medium text-slate-200">{selected.name}</span>
            <button
              onClick={() => setSelectedId(null)}
              className="text-slate-400 hover:text-slate-200"
            >
              关闭
            </button>
          </div>
          <div className="mb-2 rounded border border-ink-700 bg-ink-950 p-2 text-[11px] text-slate-400">
            <div className="font-mono text-slate-300">{selected.instance_id}</div>
            <div className="mt-1">
              {selected.region}
              {selected.zone ? ` / ${selected.zone}` : ""} · {selected.status} ·{" "}
              {selected.instance_type ?? "-"}
            </div>
            <div className="mt-1">
              公网 {selected.public_ip ?? "-"} · 私网 {selected.private_ip ?? "-"}
            </div>
            {selected.linked_host_name && (
              <div className="mt-1 text-emerald-300">
                已关联主机：{selected.linked_host_name}（{selected.link_reason}）
              </div>
            )}
          </div>

          <div className="mb-1 text-[11px] font-medium text-slate-400">
            挂载云硬盘 EVS（{selectedDisks.length}）
          </div>
          <div className="mb-3 space-y-1">
            {selectedDisks.map((r) => {
              const att = attachmentsOf(r.data).find((a) => a.server_id === selected.instance_id);
              return (
                <div key={r.resource_id} className="rounded border border-ink-700 bg-ink-950 p-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate text-slate-200">{r.name}</span>
                    <span className="shrink-0 font-mono text-[10px] text-slate-500">
                      {att?.device ?? "-"}
                    </span>
                  </div>
                  <div className="mt-0.5 text-[10px] text-slate-500">
                    {strField(r.data, "size")} GiB · {strField(r.data, "volume_type")} ·{" "}
                    {r.status ?? "-"}
                  </div>
                </div>
              );
            })}
            {selectedDisks.length === 0 && (
              <div className="text-[11px] text-slate-600">未发现挂载磁盘</div>
            )}
          </div>

          <div className="mb-1 text-[11px] font-medium text-slate-400">
            弹性公网 IP（{selectedEips.length}）
          </div>
          <div className="mb-3 space-y-1">
            {selectedEips.map((r) => (
              <div key={r.resource_id} className="rounded border border-ink-700 bg-ink-950 p-1.5">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-mono text-slate-200">
                    {strField(r.data, "public_ip_address")}
                  </span>
                  <span className="text-[10px] text-slate-500">
                    {strField(r.data, "bandwidth_size")} Mbps
                  </span>
                </div>
                <div className="mt-0.5 text-[10px] text-slate-500">
                  状态 {r.status ?? "-"} · 计费/共享类型{" "}
                  {strField(r.data, "bandwidth_share_type")}
                </div>
              </div>
            ))}
            {selectedEips.length === 0 && (
              <div className="text-[11px] text-slate-600">未发现匹配的 EIP</div>
            )}
          </div>

          <div className="mb-1 text-[11px] font-medium text-slate-400">
            HSS 企业主机安全（{selectedHss.length}）
          </div>
          <div className="mb-3 space-y-1">
            {selectedHss.map((r) => (
              <div key={r.resource_id} className="rounded border border-ink-700 bg-ink-950 p-1.5">
                <div className="text-slate-200">{r.name}</div>
                <div className="mt-0.5 text-[10px] text-slate-500">
                  Agent {strField(r.data, "agent_status")} · 防护{" "}
                  {strField(r.data, "protect_status")} · 漏洞{" "}
                  {strField(r.data, "vulnerability")} · 基线{" "}
                  {strField(r.data, "baseline")} · 入侵{" "}
                  {strField(r.data, "intrusion")}
                </div>
              </div>
            ))}
            {selectedHss.length === 0 && (
              <div className="text-[11px] text-slate-600">未匹配到 HSS 主机</div>
            )}
          </div>
        </aside>
      )}
    </div>
  );
}

import { useCallback, useEffect, useMemo, useState } from "react";
import {
  getCloudCost,
  listCloudAccounts,
  listCloudInstances,
  listCloudResources,
} from "./api/cloud";
import { toErrorMessage } from "./api/errors";
import { useDataChanged, useResourceChanged } from "./hooks/useDataChanged";
import { useMessageNotifier } from "./MessageCenter";
import { formatTime } from "./lib/format";
import { triggerTask } from "./lib/scheduler";
import { notifyResourcesChanged } from "./lib/resourceEvents";
import { btnCls, btnGhostCls, inputCls } from "./lib/ui";
import CloudFinancePanel from "./cloud/CloudFinancePanel";
import {
  RESOURCE_GROUPS,
  attachmentsOf,
  currentPeriod,
  instanceKey,
  providerLabel,
  resourceKey,
  resourceSummary,
  strField,
} from "./cloud/model";
import type {
  CloudAccount,
  CloudCostRecord,
  CloudInstance,
  CloudResource,
  CloudSyncResult,
} from "./cloud/model";

interface CloudViewProps {
  accountId: string | null;
  resourceType: string | null;
  selectedItemKey: string | null;
  onSelectItem: (type: string, key: string | null) => void;
}

export default function CloudView({
  accountId,
  resourceType,
  selectedItemKey,
  onSelectItem,
}: CloudViewProps) {
  const [accounts, setAccounts] = useState<CloudAccount[]>([]);
  const [instances, setInstances] = useState<CloudInstance[]>([]);
  const [resources, setResources] = useState<CloudResource[]>([]);
  const [cost, setCost] = useState<CloudCostRecord | null>(null);
  const [period, setPeriod] = useState(currentPeriod());
  const [busy, setBusy] = useState(false);
  const notify = useMessageNotifier();
  const reportError = useCallback(
    (title: string, err: unknown) => {
      const text = toErrorMessage(err);
      notify({
        level: "error",
        title,
        summary: text.slice(0, 90),
        content: text,
        page: "云平台",
        pageId: "cloud",
      });
    },
    [notify],
  );

  const selectedAccount = accounts.find((a) => a.id === accountId) ?? null;

  const loadAccountData = useCallback(async (id: string | null) => {
    if (!id) {
      setInstances([]);
      setResources([]);
      return;
    }
    const [inst, res] = await Promise.all([
      listCloudInstances(id),
      listCloudResources(id),
    ]);
    setInstances(inst);
    setResources(res);
  }, []);

  useEffect(() => {
    let cancelled = false;
    setCost(null);
    (async () => {
      try {
        const list = await listCloudAccounts();
        if (cancelled) return;
        setAccounts(list);
        if (accountId && list.some((a) => a.id === accountId)) {
          await loadAccountData(accountId);
        } else {
          setInstances([]);
          setResources([]);
        }
      } catch (err) {
        if (!cancelled) reportError("云平台加载失败", err);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [accountId, loadAccountData, reportError]);

  const reloadCached = useCallback(async () => {
    try {
      const list = await listCloudAccounts();
      setAccounts(list);
      if (accountId && list.some((a) => a.id === accountId)) {
        await loadAccountData(accountId);
      }
    } catch {
      /* best effort cache reload */
    }
  }, [accountId, loadAccountData]);

  // Reload cached rows when the backend cloud.assets task finishes or local
  // resource CRUD changes.
  useDataChanged(["cloud.assets"], () => {
    void reloadCached();
  });
  useResourceChanged(() => {
    void reloadCached();
  });

  async function refreshAll() {
    try {
      await reloadCached();
      notifyResourcesChanged();
    } catch (err) {
      reportError("刷新云账号失败", err);
    }
  }

  async function syncSelected() {
    if (!selectedAccount) {
      notify({
        level: "warning",
        title: "请先选择云账号",
        summary: "无法对「全部云账号」执行同步，请在左侧选择具体账号",
        content: "无法对「全部云账号」执行同步，请在左侧选择具体账号。",
        page: "云平台",
        pageId: "cloud",
        key: "cloud-sync-no-account",
      });
      return;
    }
    setBusy(true);
    try {
      const periodArg = period.trim() || null;
      const results = await triggerTask<CloudSyncResult[]>("cloud.assets", {
        accountId: selectedAccount.id,
        period: periodArg,
      });
      const result = results[0];
      if (result) {
        const lines = [
          `同步完成：${result.account_name} 共 ${result.instance_count} 台 ECS 实例、${result.resource_count ?? 0} 项扩展资源，${result.linked_count} 台已自动关联主机`,
        ];
        if (result.cost) {
          lines.push(`费用 ${result.cost.period}：${result.cost.total} ${result.cost.currency}`);
          setCost(result.cost);
        }
        if (result.cost_error) {
          lines.push(`费用查询失败：${result.cost_error}`);
        }
        notify({
          key: `cloud-sync-${result.account_id}`,
          level: result.cost_error ? "warning" : "success",
          title: result.cost_error ? "云同步完成（费用查询失败）" : "云同步完成",
          summary: lines[0],
          content: lines.join("\n"),
          page: "云平台",
          pageId: "cloud",
        });
      }
      await loadAccountData(selectedAccount.id);
      notifyResourcesChanged();
      // Refresh the finance dashboard through the backend task as well.
      void triggerTask("cloud.finance", { accountId: selectedAccount.id }, false).catch(
        () => {},
      );
    } catch (err) {
      reportError("云同步失败", err);
    } finally {
      setBusy(false);
    }
  }

  async function queryCost() {
    if (!selectedAccount) {
      notify({
        level: "warning",
        title: "请先选择云账号",
        summary: "无法对「全部云账号」查询费用，请在左侧选择具体账号",
        content: "无法对「全部云账号」查询费用，请在左侧选择具体账号。",
        page: "云平台",
        pageId: "cloud",
        key: "cloud-cost-no-account",
      });
      return;
    }
    setBusy(true);
    try {
      const record = await getCloudCost(selectedAccount.id, period.trim(), false);
      setCost(record);
    } catch (err) {
      reportError("查询费用失败", err);
    } finally {
      setBusy(false);
    }
  }

  const linkedCount = instances.filter((i) => i.linked_host_name).length;

  const accountNames = useMemo(
    () => new Map(accounts.map((a) => [a.id, a.name])),
    [accounts],
  );

  const byType = useMemo(() => {
    const map: Record<string, CloudResource[]> = {};
    for (const r of resources) {
      (map[r.resource_type] ??= []).push(r);
    }
    return map;
  }, [resources]);

  const selectedInstance =
    resourceType === "ecs" && selectedItemKey
      ? instances.find((i) => instanceKey(i) === selectedItemKey) ?? null
      : null;
  const selectedResource =
    resourceType && resourceType !== "ecs" && selectedItemKey
      ? resources.find((r) => resourceKey(r) === selectedItemKey) ?? null
      : null;

  const selectedDisks = useMemo(() => {
    if (!selectedInstance) return [];
    return (byType.evs ?? []).filter((r) =>
      attachmentsOf(r.data).some((a) => a.server_id === selectedInstance.instance_id),
    );
  }, [byType, selectedInstance]);

  const selectedEips = useMemo(() => {
    if (!selectedInstance) return [];
    return (byType.eip ?? []).filter((r) => {
      const privateIp = strField(r.data, "private_ip_address");
      const publicIp = strField(r.data, "public_ip_address");
      return (
        (selectedInstance.private_ip && privateIp === selectedInstance.private_ip) ||
        (selectedInstance.public_ip && publicIp === selectedInstance.public_ip)
      );
    });
  }, [byType, selectedInstance]);

  const selectedHss = useMemo(() => {
    if (!selectedInstance) return [];
    return (byType.hss_host ?? []).filter((r) => {
      const rid = strField(r.data, "resource_id");
      const hid = strField(r.data, "host_id");
      const ip = strField(r.data, "private_ip");
      const pub = strField(r.data, "public_ip");
      return (
        rid === selectedInstance.instance_id ||
        hid === selectedInstance.instance_id ||
        (selectedInstance.private_ip && ip === selectedInstance.private_ip) ||
        (selectedInstance.public_ip && pub === selectedInstance.public_ip)
      );
    });
  }, [byType, selectedInstance]);

  const activeResources =
    resourceType && resourceType !== "ecs" ? byType[resourceType] ?? [] : [];
  const activeResourceLabel =
    RESOURCE_GROUPS.find((g) => g.type === resourceType)?.label ?? resourceType ?? "";

  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto p-4 text-xs">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="truncate text-sm font-medium text-slate-200">
            {selectedAccount
              ? `${providerLabel(selectedAccount.provider)}（${selectedAccount.name}）`
              : accounts.length === 0
                ? "云平台"
                : "未选择云账号"}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button onClick={refreshAll} disabled={busy} className={btnGhostCls}>
              刷新
            </button>
            {resourceType && (
              <>
                <input
                  className={`${inputCls} w-28`}
                  value={period}
                  onChange={(e) => setPeriod(e.target.value)}
                  placeholder="YYYY-MM"
                />
                <button
                  onClick={queryCost}
                  disabled={busy || !selectedAccount}
                  title={selectedAccount ? undefined : "请先在左侧选择具体云账号"}
                  className={btnGhostCls}
                >
                  查询费用
                </button>
              </>
            )}
            <button
              onClick={syncSelected}
              disabled={busy || !selectedAccount}
              title={selectedAccount ? undefined : "请先在左侧选择具体云账号"}
              className={btnCls}
            >
              {busy ? "处理中…" : "同步实例 + 费用"}
            </button>
          </div>
        </div>

        {resourceType && cost && (
          <div className="mb-4 rounded border border-ink-700 bg-ink-900 p-3">
            <div className="mb-2 flex items-center justify-between">
              <span className="font-medium text-slate-300">
                费用 · {cost.period} · {providerLabel(cost.provider)}
              </span>
              <span className="text-[10px] text-slate-500">
                获取于 {formatTime(cost.fetched_at)}
              </span>
            </div>
            <div className="mb-2 text-2xl font-semibold text-sky-300">
              {cost.total.toFixed(2)}{" "}
              <span className="text-sm font-normal text-slate-400">{cost.currency}</span>
            </div>
            {cost.by_product.length > 0 ? (
              <table className="w-full text-[11px]">
                <thead className="text-slate-500">
                  <tr>
                    <th className="text-left font-normal">产品</th>
                    <th className="w-32 text-right font-normal">金额</th>
                  </tr>
                </thead>
                <tbody>
                  {cost.by_product.map((item) => (
                    <tr key={item.product} className="border-t border-ink-800">
                      <td className="py-1 text-slate-300">{item.product}</td>
                      <td className="py-1 text-right text-slate-300">
                        {item.amount.toFixed(2)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : (
              <div className="text-slate-500">该账期没有按产品拆分的费用记录</div>
            )}
          </div>
        )}

        {!resourceType ? (
          accounts.length === 0 ? (
            <div className="rounded border border-ink-700 bg-ink-900 px-4 py-8 text-center text-slate-500">
              暂无云账号，点击左侧顶部「添加资源」添加。
            </div>
          ) : !selectedAccount ? (
            <div className="rounded border border-ink-700 bg-ink-900 px-4 py-8 text-center text-slate-500">
              请在左侧选择云账号查看费用看板。
            </div>
          ) : (
            <CloudFinancePanel
              key={selectedAccount.id}
              account={selectedAccount}
            />
          )
        ) : resourceType === "ecs" ? (
          <>
            <div className="mb-2 flex items-center justify-between">
              <span className="font-medium text-slate-300">
                ECS 实例（{instances.length}，已关联主机 {linkedCount}）
              </span>
              <button
                onClick={() =>
                  loadAccountData(accountId).catch((e) => reportError("刷新资产列表失败", e))
                }
                className={btnGhostCls}
              >
                刷新列表
              </button>
            </div>

            <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
              <table className="w-full min-w-[1080px] text-left text-[11px]">
                <thead className="bg-ink-950 text-slate-500">
                  <tr>
                    <th className="px-2 py-2 font-normal">实例</th>
                    <th className="px-2 py-2 font-normal">云 / 账号</th>
                    <th className="px-2 py-2 font-normal">状态</th>
                    <th className="px-2 py-2 font-normal">区域/可用区</th>
                    <th className="px-2 py-2 font-normal">公网 IP</th>
                    <th className="px-2 py-2 font-normal">私网 IP</th>
                    <th className="px-2 py-2 font-normal">规格</th>
                    <th className="px-2 py-2 font-normal">关联主机</th>
                    <th className="px-2 py-2 font-normal">磁盘/EIP/HSS</th>
                  </tr>
                </thead>
                <tbody>
                  {instances.length === 0 && (
                    <tr>
                      <td colSpan={9} className="px-3 py-6 text-center text-slate-500">
                        暂无已同步 ECS 实例；选择账号后点击「同步实例 + 费用」。
                      </td>
                    </tr>
                  )}
                  {instances.map((inst) => {
                    const key = instanceKey(inst);
                    const active = key === selectedItemKey;
                    const disks = (byType.evs ?? []).filter((r) =>
                      attachmentsOf(r.data).some(
                        (a) => a.server_id === inst.instance_id,
                      ),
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
                        key={key}
                        onClick={() => onSelectItem("ecs", active ? null : key)}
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
                        <td className="px-2 py-1.5 text-slate-400">
                          <div>{providerLabel(inst.provider)}</div>
                          <div className="text-[10px] text-slate-500">
                            {accountNames.get(inst.account_id) ?? inst.account_id}
                          </div>
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">{inst.status}</td>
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
                        <td className="px-2 py-1.5 text-slate-500">
                          {inst.instance_type ?? "-"}
                        </td>
                        <td className="px-2 py-1.5">
                          {inst.linked_host_name ? (
                            <span className="rounded bg-emerald-900/40 px-1.5 py-0.5 text-emerald-300">
                              {inst.linked_host_name}
                              {inst.link_reason ? ` · ${inst.link_reason}` : ""}
                            </span>
                          ) : (
                            <span className="text-slate-600">未关联</span>
                          )}
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">
                          EVS {disks} · EIP {eips} · HSS {hss ? "有" : "-"}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </>
        ) : (
          <>
            <div className="mb-2 flex items-center justify-between">
              <span className="font-medium text-slate-300">
                {activeResourceLabel}（{activeResources.length}）
              </span>
              <button
                onClick={() =>
                  loadAccountData(accountId).catch((e) => reportError("刷新资产列表失败", e))
                }
                className={btnGhostCls}
              >
                刷新列表
              </button>
            </div>

            <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
              <table className="w-full min-w-[960px] text-left text-[11px]">
                <thead className="bg-ink-950 text-slate-500">
                  <tr>
                    <th className="px-2 py-2 font-normal">名称</th>
                    <th className="px-2 py-2 font-normal">资源 ID</th>
                    <th className="px-2 py-2 font-normal">云 / 账号</th>
                    <th className="px-2 py-2 font-normal">地域</th>
                    <th className="px-2 py-2 font-normal">状态</th>
                    <th className="px-2 py-2 font-normal">关键信息</th>
                  </tr>
                </thead>
                <tbody>
                  {activeResources.length === 0 && (
                    <tr>
                      <td colSpan={6} className="px-3 py-6 text-center text-slate-500">
                        暂无该类型的云资源。
                      </td>
                    </tr>
                  )}
                  {activeResources.map((r) => {
                    const key = resourceKey(r);
                    const active = key === selectedItemKey;
                    return (
                      <tr
                        key={key}
                        onClick={() => onSelectItem(resourceType || "ecs", active ? null : key)}
                        className={`cursor-pointer border-t border-ink-800 hover:bg-ink-800/60 ${
                          active ? "bg-sky-950/40" : ""
                        }`}
                      >
                        <td className="px-2 py-1.5 text-slate-200">{r.name || "-"}</td>
                        <td className="px-2 py-1.5 font-mono text-slate-400">
                          {r.resource_id}
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">
                          <div>{providerLabel(r.provider)}</div>
                          <div className="text-[10px] text-slate-500">
                            {accountNames.get(r.account_id) ?? r.account_id}
                          </div>
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">{r.region}</td>
                        <td className="px-2 py-1.5 text-slate-400">{r.status ?? "-"}</td>
                        <td className="max-w-[320px] truncate px-2 py-1.5 text-slate-500">
                          {resourceSummary(r.data)}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </>
        )}
      </main>

      {resourceType === "ecs" && selectedInstance && (
        <aside className="w-[26rem] shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs">
          <div className="mb-2 flex items-center justify-between">
            <span className="font-medium text-slate-200">{selectedInstance.name}</span>
            <button
              onClick={() => onSelectItem("ecs", null)}
              className="text-slate-400 hover:text-slate-200"
            >
              关闭
            </button>
          </div>
          <div className="mb-2 rounded border border-ink-700 bg-ink-950 p-2 text-[11px] text-slate-400">
            <div className="font-mono text-slate-300">{selectedInstance.instance_id}</div>
            <div className="mt-1">
              {providerLabel(selectedInstance.provider)} ·{" "}
              {accountNames.get(selectedInstance.account_id) ?? selectedInstance.account_id}
            </div>
            <div className="mt-1">
              {selectedInstance.region}
              {selectedInstance.zone ? ` / ${selectedInstance.zone}` : ""} ·{" "}
              {selectedInstance.status} · {selectedInstance.instance_type ?? "-"}
            </div>
            <div className="mt-1">
              公网 {selectedInstance.public_ip ?? "-"} · 私网{" "}
              {selectedInstance.private_ip ?? "-"}
            </div>
            {selectedInstance.linked_host_name && (
              <div className="mt-1 text-emerald-300">
                已关联主机：{selectedInstance.linked_host_name}（
                {selectedInstance.link_reason}）
              </div>
            )}
          </div>

          <div className="mb-1 text-[11px] font-medium text-slate-400">
            挂载云硬盘 EVS（{selectedDisks.length}）
          </div>
          <div className="mb-3 space-y-1">
            {selectedDisks.map((r) => {
              const att = attachmentsOf(r.data).find(
                (a) => a.server_id === selectedInstance.instance_id,
              );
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

      {resourceType && resourceType !== "ecs" && selectedResource && (
        <aside className="w-[26rem] shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs">
          <div className="mb-2 flex items-center justify-between gap-2">
            <span className="truncate font-medium text-slate-200">
              {selectedResource.name || selectedResource.resource_id}
            </span>
            <button
              onClick={() => onSelectItem(resourceType, null)}
              className="shrink-0 text-slate-400 hover:text-slate-200"
            >
              关闭
            </button>
          </div>
          <div className="mb-2 rounded border border-ink-700 bg-ink-950 p-2 text-[11px] text-slate-400">
            <div className="font-mono text-slate-300">{selectedResource.resource_id}</div>
            <div className="mt-1">
              {activeResourceLabel} · {providerLabel(selectedResource.provider)} ·{" "}
              {accountNames.get(selectedResource.account_id) ??
                selectedResource.account_id}
            </div>
            <div className="mt-1">
              {selectedResource.region} · 状态 {selectedResource.status ?? "-"}
            </div>
            <div className="mt-1 text-[10px] text-slate-500">
              采集于 {formatTime(selectedResource.fetched_at)}
            </div>
          </div>
          <div className="mb-1 text-[11px] font-medium text-slate-400">资源字段</div>
          <div className="space-y-1">
            {Object.entries(selectedResource.data).length === 0 && (
              <div className="text-[11px] text-slate-600">无扩展字段</div>
            )}
            {Object.entries(selectedResource.data).map(([key, value]) => (
              <div key={key} className="rounded border border-ink-700 bg-ink-950 p-1.5">
                <div className="font-mono text-[10px] text-slate-500">{key}</div>
                <div className="mt-0.5 break-all font-mono text-[11px] whitespace-pre-wrap text-slate-300">
                  {value === null || value === undefined
                    ? "-"
                    : typeof value === "object"
                      ? JSON.stringify(value, null, 2)
                      : String(value)}
                </div>
              </div>
            ))}
          </div>
        </aside>
      )}

    </div>
  );
}

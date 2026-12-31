import { useCallback, useEffect, useState } from "react";
import { toErrorMessage } from "./api/errors";
import {
  listRegistryConfigs,
  listRegistryInstances,
  listRegistryServices,
  listRegistrySources,
} from "./api/registry";
import { useDataChanged, useResourceChanged } from "./hooks/useDataChanged";
import { useMessageNotifier } from "./MessageCenter";
import { displayNamespace } from "./lib/format";
import { triggerTask } from "./lib/scheduler";
import { notifyResourcesChanged } from "./lib/resourceEvents";
import { btnCls, btnGhostCls, inputCls } from "./lib/ui";
import CodeBlock from "./CodeBlock";
import {
  configKey,
  formatBytes,
  instanceMatchesService,
  serviceKey,
} from "./registry/model";
import type {
  RegistryConfig,
  RegistrySource,
  RegistrySyncResult,
  ServiceInstance,
  ServiceSummary,
} from "./registry/model";

interface RegistryViewProps {
  sourceId: string | null;
  page: "services" | "configs";
}

export default function RegistryView({
  sourceId,
  page,
}: RegistryViewProps) {
  const [sources, setSources] = useState<RegistrySource[]>([]);
  const [services, setServices] = useState<ServiceSummary[]>([]);
  const [instances, setInstances] = useState<ServiceInstance[]>([]);
  const [configs, setConfigs] = useState<RegistryConfig[]>([]);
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
        page: "注册配置中心",
        pageId: "registry",
      });
    },
    [notify],
  );
  const [namespaceFilter, setNamespaceFilter] = useState("");
  const [selectedServiceKey, setSelectedServiceKey] = useState<string | null>(null);
  const [selectedConfigKey, setSelectedConfigKey] = useState<string | null>(null);
  const [configSearch, setConfigSearch] = useState("");
  const selectedSource = sources.find((s) => s.id === sourceId) ?? null;

  const loadSources = useCallback(async () => {
    try {
      const list = await listRegistrySources();
      setSources(list);
    } catch (err) {
      reportError("注册配置中心加载失败", err);
    }
  }, [reportError]);

  const loadData = useCallback(async (id: string | null) => {
    if (!id) {
      setServices([]);
      setInstances([]);
      setConfigs([]);
      return;
    }
    const [svc, inst, cfg] = await Promise.all([
      listRegistryServices(id),
      listRegistryInstances(id),
      listRegistryConfigs(id, null),
    ]);
    setServices(svc);
    setInstances(inst);
    setConfigs(cfg);
    setSelectedConfigKey((current) => {
      if (!current) return null;
      return cfg.some((c) => configKey(c) === current) ? current : null;
    });
  }, []);

  useEffect(() => {
    void loadSources();
  }, [loadSources]);

  useEffect(() => {
    setNamespaceFilter("");
    setSelectedServiceKey(null);
    setSelectedConfigKey(null);
    if (!sourceId) {
      setServices([]);
      setInstances([]);
      setConfigs([]);
      return;
    }
    loadData(sourceId).catch((err) => reportError("加载注册中心数据失败", err));
  }, [sourceId, loadData, reportError]);

  // Reload cached rows when the backend registry.sync task finishes or local
  // resource CRUD changes.
  useDataChanged(["registry"], () => {
    if (sourceId) {
      void loadData(sourceId).catch(() => {
        /* best effort cache reload */
      });
    }
  });
  useResourceChanged(() => {
    void loadSources();
    if (sourceId) {
      void loadData(sourceId).catch(() => {});
    }
  });

  async function syncSelected() {
    if (!selectedSource) {
      notify({
        level: "warning",
        title: "请先选择注册中心",
        summary: "同步前需要在左侧选择一个 Nacos 连接",
        content: "同步前需要在左侧选择一个 Nacos 连接。",
        page: "注册配置中心",
        pageId: "registry",
        key: "registry-sync-no-source",
      });
      return;
    }
    setBusy(true);
    try {
      const results = await triggerTask<RegistrySyncResult[]>("registry.sync", {
        sourceId: selectedSource.id,
      });
      const result = results[0];
      if (result) {
        const namespaceText =
          result.namespaces.length > 0 ? `；命名空间：${result.namespaces.join(", ")}` : "";
        const summary = `同步完成：${result.source_name} 共 ${result.service_count} 个服务、${result.instance_count} 个实例（${result.healthy_count} 个健康）、${result.config_count ?? 0} 个配置${namespaceText}`;
        notify({
          key: `registry-sync-${result.source_id}`,
          level: "success",
          title: "注册配置同步完成",
          summary,
          content: summary,
          page: "注册配置中心",
          pageId: "registry",
        });
      }
      await loadData(selectedSource.id);
      notifyResourcesChanged();
    } catch (err) {
      reportError("注册配置同步失败", err);
    } finally {
      setBusy(false);
    }
  }

  const namespaceOptions = Array.from(
    new Set([
      ...instances.map((i) => displayNamespace(i.namespace)),
      ...services.map((s) => displayNamespace(s.namespace)),
      ...configs.map((c) => displayNamespace(c.namespace)),
    ]),
  ).sort((a, b) => a.localeCompare(b));
  const visibleServices = namespaceFilter
    ? services.filter((svc) => displayNamespace(svc.namespace) === namespaceFilter)
    : services;
  const visibleInstances = namespaceFilter
    ? instances.filter((inst) => displayNamespace(inst.namespace) === namespaceFilter)
    : instances;
  const selectedService =
    visibleServices.find((svc) => serviceKey(svc) === selectedServiceKey) ?? null;
  const displayedInstances = selectedService
    ? visibleInstances.filter((inst) => instanceMatchesService(inst, selectedService))
    : visibleInstances;

  useEffect(() => {
    if (
      selectedServiceKey &&
      !visibleServices.some((svc) => serviceKey(svc) === selectedServiceKey)
    ) {
      setSelectedServiceKey(null);
    }
  }, [selectedServiceKey, visibleServices]);
  const visibleConfigs = configs
    .filter((c) => {
      if (!namespaceFilter) return true;
      return displayNamespace(c.namespace) === namespaceFilter;
    })
    .filter((c) => {
      const q = configSearch.trim().toLowerCase();
      if (!q) return true;
      return (
        c.data_id.toLowerCase().includes(q) ||
        c.group.toLowerCase().includes(q) ||
        (c.description ?? "").toLowerCase().includes(q) ||
        c.content.toLowerCase().includes(q)
      );
    });
  const selectedConfig =
    visibleConfigs.find((c) => configKey(c) === selectedConfigKey) ??
    configs.find((c) => configKey(c) === selectedConfigKey) ??
    null;

  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto p-4 text-xs">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="truncate text-sm font-medium text-slate-200">
            {selectedSource ? `Nacos（${selectedSource.name}）` : "Nacos"}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <select
              className={`${inputCls} w-40`}
              value={namespaceFilter}
              onChange={(e) => {
                setNamespaceFilter(e.target.value);
                setSelectedServiceKey(null);
              }}
              title="按命名空间筛选（同步自动覆盖全部命名空间）"
            >
              <option value="">全部命名空间</option>
              {namespaceOptions.map((ns) => (
                <option key={ns} value={ns}>
                  {displayNamespace(ns)}
                </option>
              ))}
            </select>
            <button
              onClick={syncSelected}
              disabled={busy || !selectedSource}
              className={btnCls}
            >
              {busy ? "同步中…" : "同步服务 / 实例 / 配置"}
            </button>
            <button
              onClick={() =>
                loadData(sourceId).catch((e) => reportError("刷新列表失败", e))
              }
              className={btnGhostCls}
            >
              刷新列表
            </button>
          </div>
        </div>

        {page === "services" ? (
          <div className="flex items-start gap-3">
            <div className="w-60 shrink-0 overflow-hidden rounded border border-ink-700 bg-ink-900">
              <div className="flex items-center justify-between border-b border-ink-700 bg-ink-950 px-2.5 py-2 text-[11px]">
                <span className="font-medium text-slate-300">
                  服务列表（{visibleServices.length}）
                </span>
                <span className="text-[10px] text-slate-500">点击筛选实例</span>
              </div>
              <div className="max-h-[calc(100vh-280px)] space-y-1.5 overflow-y-auto p-1.5">
                <button
                  type="button"
                  onClick={() => setSelectedServiceKey(null)}
                  className={`w-full rounded border px-2 py-1.5 text-left text-[11px] transition-colors ${
                    selectedServiceKey === null
                      ? "border-sky-500 bg-sky-950/40"
                      : "border-ink-700 bg-ink-950/40 hover:border-ink-600 hover:bg-ink-800/60"
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span
                      className={`font-medium ${
                        selectedServiceKey === null ? "text-sky-300" : "text-slate-200"
                      }`}
                    >
                      全部
                    </span>
                    <span className="shrink-0 text-[10px] text-slate-500">
                      {visibleInstances.length} 实例
                    </span>
                  </div>
                  <div className="mt-0.5 truncate text-[10px] text-slate-500">
                    显示全部服务的实例
                  </div>
                </button>
                {visibleServices.map((svc) => {
                  const key = serviceKey(svc);
                  const active = key === selectedServiceKey;
                  const instanceCount = visibleInstances.filter((inst) =>
                    instanceMatchesService(inst, svc),
                  ).length;
                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setSelectedServiceKey(key)}
                      title={`${displayNamespace(svc.namespace)} / ${svc.group} / ${svc.service}`}
                      className={`w-full rounded border px-2 py-1.5 text-left text-[11px] transition-colors ${
                        active
                          ? "border-sky-500 bg-sky-950/40"
                          : "border-ink-700 bg-ink-950/40 hover:border-ink-600 hover:bg-ink-800/60"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className={`truncate font-medium ${
                            active ? "text-sky-300" : "text-slate-200"
                          }`}
                        >
                          {svc.service}
                        </span>
                        <span
                          className={`shrink-0 text-[10px] ${
                            svc.healthy_count === svc.instance_count
                              ? "text-emerald-300"
                              : "text-amber-300"
                          }`}
                        >
                          {svc.healthy_count}/{svc.instance_count}
                        </span>
                      </div>
                      <div className="mt-0.5 flex items-center justify-between gap-2 text-[10px] text-slate-500">
                        <span className="truncate">
                          {displayNamespace(svc.namespace)} · {svc.group}
                        </span>
                        <span className="shrink-0">{instanceCount} 实例</span>
                      </div>
                      <div className="mt-0.5 truncate text-[10px] text-slate-600">
                        {svc.registry_name}
                      </div>
                    </button>
                  );
                })}
                {visibleServices.length === 0 && (
                  <div className="px-2 py-5 text-center text-[11px] text-slate-500">
                    暂无已同步服务；选择注册中心后点击「同步服务 / 实例 / 配置」。
                  </div>
                )}
              </div>
            </div>

            <div className="min-w-0 flex-1">
              <div className="mb-2 flex items-center justify-between gap-2">
                <span className="font-medium text-slate-300">
                  服务实例（{displayedInstances.length}）
                  {selectedService && (
                    <span className="ml-1.5 text-[11px] font-normal text-slate-500">
                      · {displayNamespace(selectedService.namespace)} /{" "}
                      {selectedService.group} / {selectedService.service}
                    </span>
                  )}
                </span>
              </div>
              <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
                <table className="w-full min-w-[720px] text-[11px]">
                  <thead className="bg-ink-950 text-slate-500">
                    <tr>
                      <th className="px-2 py-2 text-left font-normal">命名空间</th>
                      <th className="px-2 py-2 text-left font-normal">服务</th>
                      <th className="px-2 py-2 text-left font-normal">分组</th>
                      <th className="px-2 py-2 text-left font-normal">地址</th>
                      <th className="px-2 py-2 text-left font-normal">健康</th>
                      <th className="px-2 py-2 text-left font-normal">启用</th>
                      <th className="px-2 py-2 text-left font-normal">集群</th>
                      <th className="px-2 py-2 text-left font-normal">关联主机</th>
                    </tr>
                  </thead>
                  <tbody>
                    {displayedInstances.length === 0 && (
                      <tr>
                        <td colSpan={8} className="px-3 py-5 text-center text-slate-500">
                          {selectedService
                            ? "该服务暂无已同步实例。"
                            : "暂无已同步服务实例。"}
                        </td>
                      </tr>
                    )}
                    {displayedInstances.map((inst) => (
                      <tr
                        key={`${inst.registry_id}-${inst.namespace}-${inst.group}-${inst.service}-${inst.ip}-${inst.port}`}
                        className="border-t border-ink-800 hover:bg-ink-800/50"
                      >
                        <td className="px-2 py-1.5 text-slate-400">
                          {displayNamespace(inst.namespace)}
                        </td>
                        <td className="px-2 py-1.5 text-slate-200">{inst.service}</td>
                        <td className="px-2 py-1.5 text-slate-400">{inst.group}</td>
                        <td className="px-2 py-1.5 font-mono text-slate-300">
                          {inst.ip}:{inst.port}
                        </td>
                        <td className="px-2 py-1.5">
                          <span
                            className={inst.healthy ? "text-emerald-300" : "text-rose-300"}
                          >
                            {inst.healthy ? "健康" : "异常"}
                          </span>
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">
                          {inst.enabled ? "是" : "否"}
                        </td>
                        <td className="px-2 py-1.5 text-slate-500">{inst.cluster}</td>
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
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        ) : (
          <>
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <span className="font-medium text-slate-300">
                配置列表（{visibleConfigs.length}）
              </span>
              <input
                className={`${inputCls} w-64`}
                placeholder="搜索 Data ID / 分组 / 内容"
                value={configSearch}
                onChange={(e) => setConfigSearch(e.target.value)}
              />
            </div>
            <div className="mb-4 overflow-auto rounded border border-ink-700 bg-ink-900">
              <table className="w-full min-w-[820px] text-[11px]">
                <thead className="bg-ink-950 text-slate-500">
                  <tr>
                    <th className="px-2 py-2 text-left font-normal">命名空间</th>
                    <th className="px-2 py-2 text-left font-normal">Data ID</th>
                    <th className="px-2 py-2 text-left font-normal">分组</th>
                    <th className="px-2 py-2 text-left font-normal">类型</th>
                    <th className="px-2 py-2 text-left font-normal">大小</th>
                    <th className="px-2 py-2 text-left font-normal">应用 / 描述</th>
                    <th className="px-2 py-2 text-left font-normal">采集时间</th>
                  </tr>
                </thead>
                <tbody>
                  {visibleConfigs.length === 0 && (
                    <tr>
                      <td colSpan={7} className="px-3 py-5 text-center text-slate-500">
                        暂无已同步配置；选择注册中心后点击「同步服务 / 实例 / 配置」。
                      </td>
                    </tr>
                  )}
                  {visibleConfigs.map((config) => {
                    const key = configKey(config);
                    const active = key === selectedConfigKey;
                    return (
                      <tr
                        key={`${config.registry_id}-${key}`}
                        onClick={() => setSelectedConfigKey(active ? null : key)}
                        className={`cursor-pointer border-t border-ink-800 ${
                          active ? "bg-ink-800" : "hover:bg-ink-800/50"
                        }`}
                      >
                        <td className="px-2 py-1.5 text-slate-400">
                          {displayNamespace(config.namespace)}
                        </td>
                        <td className="px-2 py-1.5 font-mono text-slate-200">
                          {config.data_id}
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">{config.group}</td>
                        <td className="px-2 py-1.5">
                          <span className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] text-sky-300">
                            {config.config_type || "text"}
                          </span>
                        </td>
                        <td className="px-2 py-1.5 text-slate-400">
                          {formatBytes(config.content)}
                        </td>
                        <td className="max-w-[220px] truncate px-2 py-1.5 text-slate-500">
                          {[config.app_name, config.description].filter(Boolean).join(" · ") || "-"}
                        </td>
                        <td className="px-2 py-1.5 text-[10px] text-slate-500">
                          {new Date(config.fetched_at).toLocaleString()}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>

            {selectedConfig && (
              <div className="rounded border border-ink-700 bg-ink-900 p-3">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="font-mono text-sm text-slate-100">
                      {selectedConfig.data_id}
                    </div>
                    <div className="mt-0.5 text-[11px] text-slate-500">
                      ns={displayNamespace(selectedConfig.namespace)} · group=
                      {selectedConfig.group} · type={selectedConfig.config_type} ·{" "}
                      {formatBytes(selectedConfig.content)}
                      {selectedConfig.md5 ? ` · md5=${selectedConfig.md5}` : ""}
                    </div>
                  </div>
                  <button
                    onClick={() => setSelectedConfigKey(null)}
                    className="text-slate-400 hover:text-slate-200"
                  >
                    关闭
                  </button>
                </div>
                {selectedConfig.content ? (
                  <CodeBlock
                    code={selectedConfig.content}
                    mode="config"
                    language={selectedConfig.config_type}
                    wrap={false}
                    maxHeightClass="max-h-[560px]"
                  />
                ) : (
                  <div className="rounded border border-ink-700 bg-ink-950 p-4 text-center text-slate-500">
                    该配置内容为空，或当前账号无读取内容权限。
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </main>

    </div>
  );
}

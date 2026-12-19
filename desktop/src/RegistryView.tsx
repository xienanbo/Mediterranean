import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface RegistrySource {
  id: string;
  name: string;
  provider: string;
  server_url: string;
  namespace: string;
  group: string;
  username: string | null;
  created_at: string;
  updated_at: string;
}

interface RegistrySyncResult {
  source_id: string;
  source_name: string;
  provider: string;
  server_url: string;
  namespace: string;
  group: string;
  service_count: number;
  instance_count: number;
  healthy_count: number;
  fetched_at: string;
}

interface ServiceSummary {
  registry_id: string;
  registry_name: string;
  namespace: string;
  group: string;
  service: string;
  instance_count: number;
  healthy_count: number;
}

interface ServiceInstance {
  registry_id: string;
  namespace: string;
  group: string;
  service: string;
  ip: string;
  port: number;
  healthy: boolean;
  enabled: boolean;
  weight: number | null;
  cluster: string;
  metadata: Record<string, string>;
  fetched_at: string;
  linked_host_id: string | null;
  linked_host_name: string | null;
  link_reason: string | null;
}

const inputCls =
  "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-xs outline-none focus:border-sky-500";
const btnCls =
  "rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500 disabled:opacity-50";
const btnGhostCls =
  "rounded border border-ink-600 px-2.5 py-1 text-xs text-slate-300 hover:bg-ink-800 disabled:opacity-40";

function displayNamespace(ns: string): string {
  return ns && ns.trim() ? ns : "public";
}

export default function RegistryView() {
  const [sources, setSources] = useState<RegistrySource[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [services, setServices] = useState<ServiceSummary[]>([]);
  const [instances, setInstances] = useState<ServiceInstance[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [showAdd, setShowAdd] = useState(false);
  const [formName, setFormName] = useState("");
  const [formProvider, setFormProvider] = useState("nacos");
  const [formUrl, setFormUrl] = useState("http://127.0.0.1:8848");
  const [formNamespace, setFormNamespace] = useState("");
  const [formGroup, setFormGroup] = useState("DEFAULT_GROUP");
  const [formUsername, setFormUsername] = useState("");
  const [formPassword, setFormPassword] = useState("");

  const selectedSource = sources.find((s) => s.id === selectedId) ?? null;

  const loadData = useCallback(async (sourceId: string | null) => {
    const [svc, inst] = await Promise.all([
      invoke<ServiceSummary[]>("list_registry_services", { sourceRef: sourceId }),
      invoke<ServiceInstance[]>("list_registry_instances", { sourceRef: sourceId }),
    ]);
    setServices(svc);
    setInstances(inst);
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const list = await invoke<RegistrySource[]>("list_registry_sources");
        setSources(list);
        const first = list.length > 0 ? list[0].id : null;
        setSelectedId(first);
        await loadData(first);
      } catch (err) {
        setError(String(err));
      }
    })();
  }, [loadData]);

  async function selectSource(id: string | null) {
    setSelectedId(id);
    setError(null);
    setNotice(null);
    try {
      await loadData(id);
    } catch (err) {
      setError(String(err));
    }
  }

  async function submitAdd(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      const source = await invoke<RegistrySource>("add_registry_source", {
        name: formName,
        provider: formProvider,
        serverUrl: formUrl,
        namespace: formNamespace,
        group: formGroup || null,
        username: formUsername || null,
        password: formPassword || null,
      });
      setShowAdd(false);
      setFormName("");
      setFormUsername("");
      setFormPassword("");
      setNotice(`已添加注册中心「${source.name}」（${source.provider}）`);
      const list = await invoke<RegistrySource[]>("list_registry_sources");
      setSources(list);
      setSelectedId(source.id);
      await loadData(source.id);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function removeSelected() {
    if (!selectedSource) return;
    if (!confirm(`确定删除注册中心「${selectedSource.name}」？其凭据与已同步的服务实例会一并删除。`)) {
      return;
    }
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      await invoke("remove_registry_source", { sourceRef: selectedSource.id });
      const list = await invoke<RegistrySource[]>("list_registry_sources");
      setSources(list);
      const next = list.length > 0 ? list[0].id : null;
      setSelectedId(next);
      await loadData(next);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function syncSelected() {
    if (!selectedSource) {
      setError("请先选择注册中心");
      return;
    }
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      const results = await invoke<RegistrySyncResult[]>("sync_registry", {
        sourceRef: selectedSource.id,
      });
      const result = results[0];
      if (result) {
        setNotice(
          `同步完成：${result.source_name} 共 ${result.service_count} 个服务、${result.instance_count} 个实例（${result.healthy_count} 个健康）`,
        );
      }
      await loadData(selectedSource.id);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex min-h-0 flex-1">
      <aside className="flex w-80 shrink-0 flex-col border-r border-ink-700 bg-ink-900">
        <div className="flex items-center justify-between px-3 py-2 text-sm">
          <span className="font-medium text-slate-300">注册中心</span>
          <button
            onClick={() => setShowAdd((v) => !v)}
            className="rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500"
          >
            {showAdd ? "收起" : "+ 添加"}
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3 text-xs">
          {showAdd && (
            <form
              onSubmit={submitAdd}
              className="mb-3 space-y-2 rounded border border-ink-700 bg-ink-950 p-3"
            >
              <div className="font-medium text-sky-400">添加注册中心（Nacos）</div>
              <input
                className={inputCls}
                placeholder="名称（唯一）"
                value={formName}
                onChange={(e) => setFormName(e.target.value)}
                required
              />
              <select
                className={inputCls}
                value={formProvider}
                onChange={(e) => setFormProvider(e.target.value)}
              >
                <option value="nacos">Nacos (nacos)</option>
              </select>
              <input
                className={inputCls}
                placeholder="服务地址，如 http://127.0.0.1:8848"
                value={formUrl}
                onChange={(e) => setFormUrl(e.target.value)}
                required
              />
              <input
                className={inputCls}
                placeholder="命名空间 ID（留空 = public）"
                value={formNamespace}
                onChange={(e) => setFormNamespace(e.target.value)}
              />
              <input
                className={inputCls}
                placeholder="分组（默认 DEFAULT_GROUP）"
                value={formGroup}
                onChange={(e) => setFormGroup(e.target.value)}
              />
              <input
                className={inputCls}
                placeholder="用户名（可选，Nacos 开启鉴权时填写）"
                value={formUsername}
                onChange={(e) => setFormUsername(e.target.value)}
              />
              <input
                className={inputCls}
                type="password"
                placeholder="密码（可选，加密存储）"
                value={formPassword}
                onChange={(e) => setFormPassword(e.target.value)}
              />
              <div className="flex justify-end gap-2">
                <button type="button" onClick={() => setShowAdd(false)} className={btnGhostCls}>
                  取消
                </button>
                <button type="submit" disabled={busy} className={btnCls}>
                  {busy ? "保存中…" : "保存"}
                </button>
              </div>
            </form>
          )}

          {sources.length === 0 && !showAdd && (
            <div className="px-2 py-6 text-center text-slate-500">
              还没有注册中心，点击「+ 添加」录入 Nacos 地址。
            </div>
          )}

          <ul className="space-y-1.5">
            {sources.map((source) => {
              const active = source.id === selectedId;
              return (
                <li
                  key={source.id}
                  className={`rounded border p-2.5 ${
                    active
                      ? "border-sky-500 bg-ink-800"
                      : "border-ink-700 bg-ink-900 hover:bg-ink-800/60"
                  }`}
                >
                  <button className="w-full text-left" onClick={() => selectSource(source.id)}>
                    <div className="flex items-center justify-between">
                      <span className="font-medium text-slate-200">{source.name}</span>
                      <span className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] text-violet-300">
                        {source.provider}
                      </span>
                    </div>
                    <div className="mt-1 truncate text-slate-500">{source.server_url}</div>
                    <div className="mt-0.5 text-slate-500">
                      ns: {displayNamespace(source.namespace)} · group: {source.group}
                    </div>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto p-4 text-xs">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div>
            <div className="text-base font-medium text-slate-200">服务注册中心</div>
            <div className="mt-0.5 text-slate-500">
              {selectedSource
                ? `当前：${selectedSource.name}（${selectedSource.server_url}，ns=${displayNamespace(selectedSource.namespace)}，group=${selectedSource.group}）`
                : "未选择注册中心"}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              onClick={syncSelected}
              disabled={busy || !selectedSource}
              className={btnCls}
            >
              {busy ? "同步中…" : "同步服务与实例"}
            </button>
            <button
              onClick={() => loadData(selectedId).catch((e) => setError(String(e)))}
              className={btnGhostCls}
            >
              刷新列表
            </button>
            <button
              onClick={removeSelected}
              disabled={busy || !selectedSource}
              className="rounded border border-rose-800 px-2.5 py-1 text-xs text-rose-300 hover:bg-rose-950/40 disabled:opacity-40"
            >
              删除注册中心
            </button>
          </div>
        </div>

        {error && (
          <div className="mb-3 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
            {error}
          </div>
        )}
        {notice && (
          <div className="mb-3 whitespace-pre-wrap break-all rounded border border-sky-800 bg-sky-950/40 p-2 text-sky-200">
            {notice}
          </div>
        )}

        <div className="mb-1 font-medium text-slate-300">
          服务列表（{services.length}）
        </div>
        <div className="mb-4 overflow-auto rounded border border-ink-700 bg-ink-900">
          <table className="w-full min-w-[640px] text-[11px]">
            <thead className="bg-ink-950 text-slate-500">
              <tr>
                <th className="px-2 py-2 text-left font-normal">服务</th>
                <th className="px-2 py-2 text-left font-normal">分组</th>
                <th className="px-2 py-2 text-left font-normal">命名空间</th>
                <th className="px-2 py-2 text-left font-normal">注册中心</th>
                <th className="px-2 py-2 text-right font-normal">健康 / 总数</th>
              </tr>
            </thead>
            <tbody>
              {services.length === 0 && (
                <tr>
                  <td colSpan={5} className="px-3 py-5 text-center text-slate-500">
                    暂无已同步服务；选择注册中心后点击「同步服务与实例」。
                  </td>
                </tr>
              )}
              {services.map((svc) => (
                <tr
                  key={`${svc.registry_id}-${svc.namespace}-${svc.group}-${svc.service}`}
                  className="border-t border-ink-800"
                >
                  <td className="px-2 py-1.5 text-slate-200">{svc.service}</td>
                  <td className="px-2 py-1.5 text-slate-400">{svc.group}</td>
                  <td className="px-2 py-1.5 text-slate-400">{displayNamespace(svc.namespace)}</td>
                  <td className="px-2 py-1.5 text-slate-400">{svc.registry_name}</td>
                  <td className="px-2 py-1.5 text-right">
                    <span
                      className={
                        svc.healthy_count === svc.instance_count
                          ? "text-emerald-300"
                          : "text-amber-300"
                      }
                    >
                      {svc.healthy_count}/{svc.instance_count}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className="mb-1 font-medium text-slate-300">
          服务实例（{instances.length}）
        </div>
        <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
          <table className="w-full min-w-[820px] text-[11px]">
            <thead className="bg-ink-950 text-slate-500">
              <tr>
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
              {instances.length === 0 && (
                <tr>
                  <td colSpan={7} className="px-3 py-5 text-center text-slate-500">
                    暂无已同步服务实例。
                  </td>
                </tr>
              )}
              {instances.map((inst) => (
                <tr
                  key={`${inst.registry_id}-${inst.group}-${inst.service}-${inst.ip}-${inst.port}`}
                  className="border-t border-ink-800 hover:bg-ink-800/50"
                >
                  <td className="px-2 py-1.5 text-slate-200">{inst.service}</td>
                  <td className="px-2 py-1.5 text-slate-400">{inst.group}</td>
                  <td className="px-2 py-1.5 font-mono text-slate-300">
                    {inst.ip}:{inst.port}
                  </td>
                  <td className="px-2 py-1.5">
                    <span className={inst.healthy ? "text-emerald-300" : "text-rose-300"}>
                      {inst.healthy ? "健康" : "异常"}
                    </span>
                  </td>
                  <td className="px-2 py-1.5 text-slate-400">{inst.enabled ? "是" : "否"}</td>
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
      </main>
    </div>
  );
}

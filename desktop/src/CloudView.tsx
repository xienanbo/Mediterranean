import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface CloudAccount {
  id: string;
  name: string;
  provider: string;
  access_key_id: string;
  regions: string[];
  created_at: string;
  updated_at: string;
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
  fetched_at: string;
  linked_host_id: string | null;
  linked_host_name: string | null;
  link_reason: string | null;
}

interface CloudCostItem {
  product: string;
  amount: number;
}

interface CloudCostRecord {
  account_id: string;
  provider: string;
  period: string;
  currency: string;
  total: number;
  by_product: CloudCostItem[];
  fetched_at: string;
}

interface CloudSyncResult {
  account_id: string;
  account_name: string;
  provider: string;
  regions: string[];
  instance_count: number;
  resource_count: number;
  linked_count: number;
  fetched_at: string;
  cost: CloudCostRecord | null;
  cost_error: string | null;
}

const PROVIDER_NAMES: Record<string, string> = {
  aliyun: "阿里云",
  huawei: "华为云",
  tencent: "腾讯云",
};

function providerLabel(provider: string): string {
  return PROVIDER_NAMES[provider] ?? provider;
}

function currentPeriod(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  return `${now.getFullYear()}-${month}`;
}

function maskAccessKeyId(ak: string): string {
  if (ak.length <= 8) return ak;
  return `${ak.slice(0, 4)}****${ak.slice(-4)}`;
}

function formatTime(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString();
}

const inputCls =
  "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-xs outline-none focus:border-sky-500";
const btnCls =
  "rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500 disabled:opacity-50";
const btnGhostCls =
  "rounded border border-ink-600 px-2.5 py-1 text-xs text-slate-300 hover:bg-ink-800 disabled:opacity-40";

export default function CloudView() {
  const [accounts, setAccounts] = useState<CloudAccount[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [instances, setInstances] = useState<CloudInstance[]>([]);
  const [cost, setCost] = useState<CloudCostRecord | null>(null);
  const [period, setPeriod] = useState(currentPeriod());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [showAdd, setShowAdd] = useState(false);
  const [formName, setFormName] = useState("");
  const [formProvider, setFormProvider] = useState("aliyun");
  const [formAk, setFormAk] = useState("");
  const [formSk, setFormSk] = useState("");
  const [formRegions, setFormRegions] = useState("");

  const selectedAccount = accounts.find((a) => a.id === selectedId) ?? null;

  const loadAccounts = useCallback(async (keepSelection?: string | null) => {
    const list = await invoke<CloudAccount[]>("list_cloud_accounts");
    setAccounts(list);
    setSelectedId((current) => {
      const target = keepSelection !== undefined ? keepSelection : current;
      if (target && list.some((a) => a.id === target)) return target;
      return list.length > 0 ? list[0].id : null;
    });
  }, []);

  const loadInstances = useCallback(async (accountId: string | null) => {
    const list = await invoke<CloudInstance[]>("list_cloud_instances", {
      accountRef: accountId,
    });
    setInstances(list);
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const list = await invoke<CloudAccount[]>("list_cloud_accounts");
        setAccounts(list);
        const first = list.length > 0 ? list[0].id : null;
        setSelectedId(first);
        await loadInstances(first);
      } catch (err) {
        setError(String(err));
      }
    })();
  }, [loadInstances]);

  async function selectAccount(id: string | null) {
    setSelectedId(id);
    setError(null);
    setNotice(null);
    setCost(null);
    try {
      await loadInstances(id);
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
      const account = await invoke<CloudAccount>("add_cloud_account", {
        name: formName,
        provider: formProvider,
        accessKeyId: formAk,
        secretAccessKey: formSk,
        regions: formRegions
          .split(",")
          .map((r) => r.trim())
          .filter(Boolean),
      });
      setShowAdd(false);
      setFormName("");
      setFormAk("");
      setFormSk("");
      setFormRegions("");
      setNotice(`已添加云账号「${account.name}」（${providerLabel(account.provider)}）`);
      await loadAccounts(account.id);
      await loadInstances(account.id);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function removeSelected() {
    if (!selectedAccount) return;
    if (!confirm(`确定删除云账号「${selectedAccount.name}」？其凭据与已同步的实例/费用数据会一并删除。`)) {
      return;
    }
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      await invoke("remove_cloud_account", { accountRef: selectedAccount.id });
      setCost(null);
      const list = await invoke<CloudAccount[]>("list_cloud_accounts");
      setAccounts(list);
      const next = list.length > 0 ? list[0].id : null;
      setSelectedId(next);
      await loadInstances(next);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function syncSelected() {
    if (!selectedAccount) {
      setError("请先选择云账号");
      return;
    }
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      const periodArg = period.trim() || null;
      const results = await invoke<CloudSyncResult[]>("sync_cloud", {
        accountRef: selectedAccount.id,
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
        setNotice(lines.join("\n"));
      }
      await loadInstances(selectedAccount.id);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function queryCost() {
    if (!selectedAccount) {
      setError("请先选择云账号");
      return;
    }
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      const record = await invoke<CloudCostRecord>("get_cloud_cost", {
        accountRef: selectedAccount.id,
        period: period.trim(),
        refresh: false,
      });
      setCost(record);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const linkedCount = instances.filter((i) => i.linked_host_name).length;

  return (
    <div className="flex min-h-0 flex-1">
      <aside className="flex w-80 shrink-0 flex-col border-r border-ink-700 bg-ink-900">
        <div className="flex items-center justify-between px-3 py-2 text-sm">
          <span className="font-medium text-slate-300">云账号</span>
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
              <div className="font-medium text-sky-400">添加云账号</div>
              <input
                className={inputCls}
                placeholder="账号名称（唯一）"
                value={formName}
                onChange={(e) => setFormName(e.target.value)}
                required
              />
              <select
                className={inputCls}
                value={formProvider}
                onChange={(e) => setFormProvider(e.target.value)}
              >
                <option value="aliyun">阿里云 (aliyun)</option>
                <option value="huawei">华为云 (huawei)</option>
                <option value="tencent">腾讯云 (tencent)</option>
              </select>
              <input
                className={inputCls}
                placeholder="AccessKey ID / SecretId"
                value={formAk}
                onChange={(e) => setFormAk(e.target.value)}
                required
              />
              <input
                className={inputCls}
                type="password"
                placeholder="AccessKey Secret / SecretKey（加密存储）"
                value={formSk}
                onChange={(e) => setFormSk(e.target.value)}
                required
              />
              <input
                className={inputCls}
                placeholder="地域，逗号分隔（可空：华为默认4个/腾讯默认5个/阿里自动发现）"
                value={formRegions}
                onChange={(e) => setFormRegions(e.target.value)}
              />
              <div className="text-[10px] text-slate-500">
                密钥仅写入本地加密凭据库，列表中只显示 AK ID。
              </div>
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setShowAdd(false)}
                  className={btnGhostCls}
                >
                  取消
                </button>
                <button type="submit" disabled={busy} className={btnCls}>
                  {busy ? "保存中…" : "保存"}
                </button>
              </div>
            </form>
          )}

          {accounts.length === 0 && !showAdd && (
            <div className="px-2 py-6 text-center text-slate-500">
              还没有云账号，点击「+ 添加」录入阿里云 / 华为云 / 腾讯云账号。
            </div>
          )}

          <ul className="space-y-1.5">
            {accounts.map((account) => {
              const active = account.id === selectedId;
              return (
                <li
                  key={account.id}
                  className={`rounded border p-2.5 ${
                    active
                      ? "border-sky-500 bg-ink-800"
                      : "border-ink-700 bg-ink-900 hover:bg-ink-800/60"
                  }`}
                >
                  <button className="w-full text-left" onClick={() => selectAccount(account.id)}>
                    <div className="flex items-center justify-between">
                      <span className="font-medium text-slate-200">{account.name}</span>
                      <span className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] text-sky-300">
                        {providerLabel(account.provider)}
                      </span>
                    </div>
                    <div className="mt-1 text-slate-500">
                      AK：{maskAccessKeyId(account.access_key_id)}
                    </div>
                    <div className="mt-0.5 truncate text-slate-500">
                      地域：{account.regions.length > 0 ? account.regions.join(", ") : "默认/自动"}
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
            <div className="text-base font-medium text-slate-200">云平台资产</div>
            <div className="mt-0.5 text-slate-500">
              {selectedAccount
                ? `当前账号：${selectedAccount.name}（${providerLabel(selectedAccount.provider)}）`
                : "未选择账号"}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <input
              className={`${inputCls} w-28`}
              value={period}
              onChange={(e) => setPeriod(e.target.value)}
              placeholder="YYYY-MM"
            />
            <button
              onClick={queryCost}
              disabled={busy || !selectedAccount}
              className={btnGhostCls}
            >
              查询费用
            </button>
            <button
              onClick={syncSelected}
              disabled={busy || !selectedAccount}
              className={btnCls}
            >
              {busy ? "处理中…" : "同步实例 + 费用"}
            </button>
            <button
              onClick={removeSelected}
              disabled={busy || !selectedAccount}
              className="rounded border border-rose-800 px-2.5 py-1 text-xs text-rose-300 hover:bg-rose-950/40 disabled:opacity-40"
            >
              删除账号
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

        {cost && (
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

        <div className="mb-2 flex items-center justify-between">
          <span className="font-medium text-slate-300">
            实例列表（{instances.length}，已关联主机 {linkedCount}）
          </span>
          <button
            onClick={() => loadInstances(selectedId).catch((e) => setError(String(e)))}
            className={btnGhostCls}
          >
            刷新列表
          </button>
        </div>

        <div className="overflow-auto rounded border border-ink-700 bg-ink-900">
          <table className="w-full min-w-[880px] text-[11px]">
            <thead className="bg-ink-950 text-slate-500">
              <tr>
                <th className="px-2 py-2 text-left font-normal">实例名</th>
                <th className="px-2 py-2 text-left font-normal">实例 ID</th>
                <th className="px-2 py-2 text-left font-normal">云 / 地域</th>
                <th className="px-2 py-2 text-left font-normal">状态</th>
                <th className="px-2 py-2 text-left font-normal">公网 IP</th>
                <th className="px-2 py-2 text-left font-normal">内网 IP</th>
                <th className="px-2 py-2 text-left font-normal">规格</th>
                <th className="px-2 py-2 text-left font-normal">关联主机</th>
              </tr>
            </thead>
            <tbody>
              {instances.length === 0 && (
                <tr>
                  <td colSpan={8} className="px-3 py-6 text-center text-slate-500">
                    暂无已同步实例；选择账号后点击「同步实例 + 费用」。
                  </td>
                </tr>
              )}
              {instances.map((inst) => (
                <tr
                  key={`${inst.account_id}-${inst.instance_id}`}
                  className="border-t border-ink-800 hover:bg-ink-800/50"
                >
                  <td className="px-2 py-1.5 text-slate-200">{inst.name}</td>
                  <td className="px-2 py-1.5 font-mono text-slate-400">{inst.instance_id}</td>
                  <td className="px-2 py-1.5 text-slate-400">
                    {providerLabel(inst.provider)} / {inst.region}
                  </td>
                  <td className="px-2 py-1.5 text-slate-400">{inst.status}</td>
                  <td className="px-2 py-1.5 font-mono text-slate-400">{inst.public_ip ?? "-"}</td>
                  <td className="px-2 py-1.5 font-mono text-slate-400">{inst.private_ip ?? "-"}</td>
                  <td className="px-2 py-1.5 text-slate-500">{inst.instance_type ?? "-"}</td>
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

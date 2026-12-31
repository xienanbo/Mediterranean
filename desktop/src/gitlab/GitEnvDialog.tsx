import { useCallback, useEffect, useMemo, useState } from "react";
import { toErrorMessage } from "../api/errors";
import {
  applyGitEnvPlan,
  listGitEnvs,
  listRepoEnvBranches,
  removeGitEnv,
  resolveGitEnvPlan,
  saveGitEnv,
  setRepoEnvBranch,
} from "../api/release";
import type {
  GitEnvApplyResult,
  GitEnvPlan,
  GitEnvProfile,
  GitEnvTarget,
} from "../api/types";
import { useConfirm } from "../ui/ConfirmProvider";
import { btnCls, btnGhostCls, inputCls } from "../lib/ui";

interface EnvEditRow {
  id: string;
  name: string;
  domain: string;
  jenkins_env: string;
}

function shortSha(sha?: string | null): string {
  if (!sha) return "-";
  return sha.slice(0, 10);
}

function strategyStyle(status: string): {
  card: string;
  badge: string;
  label: string;
} {
  if (status === "recommended") {
    return {
      card: "border-emerald-500 bg-emerald-950/20",
      badge: "bg-emerald-900/60 text-emerald-300",
      label: "推荐",
    };
  }
  if (status === "available") {
    return {
      card: "border-sky-600 bg-sky-950/20",
      badge: "bg-sky-900/60 text-sky-300",
      label: "可用",
    };
  }
  return {
    card: "border-ink-700 bg-ink-950/50 opacity-90",
    badge: "bg-rose-950/60 text-rose-300",
    label: "不可用",
  };
}

function stepStyle(status: string): { icon: string; text: string; tone: string } {
  if (status === "ok") {
    return { icon: "✓", text: "text-emerald-300", tone: "bg-emerald-900/50 text-emerald-300" };
  }
  if (status === "failed") {
    return { icon: "✕", text: "text-rose-300", tone: "bg-rose-900/60 text-rose-300" };
  }
  return { icon: "–", text: "text-slate-500", tone: "bg-slate-800 text-slate-400" };
}

export function GitEnvDialog({
  onClose,
  onApplied,
}: {
  onClose: () => void;
  onApplied: () => void;
}) {
  const [envs, setEnvs] = useState<GitEnvProfile[]>([]);
  const [envId, setEnvId] = useState("");
  const [mode, setMode] = useState<"branch" | "commit">("branch");
  const [plan, setPlan] = useState<GitEnvPlan | null>(null);
  const [loadingPlan, setLoadingPlan] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const confirm = useConfirm();
  const [selectedStrategy, setSelectedStrategy] = useState<string>("");
  const [discard, setDiscard] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [applyResult, setApplyResult] = useState<GitEnvApplyResult | null>(null);
  const [showEnvConfig, setShowEnvConfig] = useState(false);
  const [envEdits, setEnvEdits] = useState<EnvEditRow[]>([]);
  const [manualOpen, setManualOpen] = useState(false);
  const [manualMap, setManualMap] = useState<Record<string, string>>({});
  const [manualDirty, setManualDirty] = useState(false);

  const loadEnvs = useCallback(async () => {
    try {
      const list = await listGitEnvs();
      setEnvs(list);
      setEnvEdits(
        list.map((e) => ({
          id: e.id,
          name: e.name,
          domain: e.domain,
          jenkins_env: e.jenkins_env,
        })),
      );
      setEnvId((current) => {
        if (current && list.some((e) => e.id === current)) return current;
        return list[0]?.id ?? "";
      });
      setError(null);
    } catch (err) {
      setError(toErrorMessage(err));
    }
  }, []);

  useEffect(() => {
    void loadEnvs();
  }, [loadEnvs]);

  const loadManual = useCallback(async (id: string) => {
    if (!id) {
      setManualMap({});
      return;
    }
    try {
      const list = await listRepoEnvBranches(id);
      const map: Record<string, string> = {};
      for (const m of list) map[m.repo_id] = m.branch;
      setManualMap(map);
      setManualDirty(false);
    } catch {
      setManualMap({});
    }
  }, []);

  const loadPlan = useCallback(async (id: string, m: "branch" | "commit") => {
    if (!id) {
      setPlan(null);
      return;
    }
    setLoadingPlan(true);
    setError(null);
    try {
      const result = await resolveGitEnvPlan(id, m);
      setPlan(result);
      setSelectedStrategy((current) => {
        const usable = result.strategies.filter(
          (s) => s.status === "recommended" || s.status === "available",
        );
        if (current && usable.some((s) => s.id === current)) return current;
        return (
          usable.find((s) => s.status === "recommended")?.id ??
          usable[0]?.id ??
          ""
        );
      });
    } catch (err) {
      setError(toErrorMessage(err));
      setPlan(null);
    } finally {
      setLoadingPlan(false);
    }
  }, []);

  useEffect(() => {
    setApplyResult(null);
    void loadPlan(envId, mode);
    void loadManual(envId);
  }, [envId, mode, loadPlan, loadManual]);

  const selectedEnv = envs.find((e) => e.id === envId) ?? null;
  const strategy = useMemo(
    () => plan?.strategies.find((s) => s.id === selectedStrategy) ?? null,
    [plan, selectedStrategy],
  );
  const strategyUsable =
    strategy?.status === "recommended" || strategy?.status === "available";
  const resolvedCount = strategy
    ? strategy.targets.filter((t) => t.status === "resolved").length
    : 0;
  const allTargets: GitEnvTarget[] = plan?.strategies[0]?.targets ?? [];

  async function saveEnvRow(row: EnvEditRow) {
    setBusy("env-save");
    setError(null);
    try {
      const saved = await saveGitEnv({
        id: row.id ? row.id : null,
        name: row.name,
        domain: row.domain,
        jenkinsEnv: row.jenkins_env,
      });
      await loadEnvs();
      setEnvId(saved.id);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  async function removeEnvRow(row: EnvEditRow) {
    if (!row.id) {
      setEnvEdits((prev) => prev.filter((e) => e.id !== row.id));
      return;
    }
    if (
      !(await confirm({
        title: "删除环境",
        message: `确定删除环境「${row.name}」？其手动分支映射也会一并删除。`,
        confirmLabel: "删除",
        danger: true,
      }))
    ) {
      return;
    }
    setBusy("env-remove");
    setError(null);
    try {
      await removeGitEnv(row.id);
      await loadEnvs();
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  async function saveManual() {
    if (!envId) return;
    setBusy("manual");
    setError(null);
    try {
      for (const target of allTargets) {
        const value = (manualMap[target.repo_id] ?? "").trim();
        await setRepoEnvBranch(target.repo_id, envId, value ? value : null);
      }
      setManualDirty(false);
      await loadManual(envId);
      await loadPlan(envId, mode);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  async function runApply(dryRun: boolean) {
    if (!envId || !strategy) return;
    setBusy(dryRun ? "dry" : "apply");
    setError(null);
    setApplyResult(null);
    try {
      const result = await applyGitEnvPlan({
        envRef: envId,
        mode,
        strategyId: strategy.id,
        discard,
        dryRun,
      });
      setApplyResult(result);
      if (!dryRun) {
        onApplied();
        void loadPlan(envId, mode);
        void loadManual(envId);
      }
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  }

  const summaryLine = applyResult
    ? `${applyResult.dry_run ? "预览" : "执行"}完成：成功 ${
        applyResult.items.filter((i) => i.ok).length
      }，失败 ${applyResult.items.filter((i) => !i.ok).length}`
    : "";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-3">
      <div className="flex max-h-[92vh] w-full max-w-5xl flex-col overflow-hidden rounded-lg border border-ink-600 bg-ink-900 shadow-xl">
        <div className="flex shrink-0 items-center justify-between border-b border-ink-700 px-4 py-2.5">
          <div className="text-sm font-medium text-slate-200">切换代码环境</div>
          <button
            type="button"
            className="rounded px-2 py-0.5 text-lg leading-none text-slate-400 hover:bg-ink-800 hover:text-slate-200"
            onClick={onClose}
          >
            ×
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4 text-xs">
          {error && (
            <div className="rounded border border-rose-800 bg-rose-950/40 px-3 py-2 text-rose-300 break-all whitespace-pre-wrap">
              {error}
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <span className="text-slate-400">环境</span>
            <select
              className={`${inputCls} w-56`}
              value={envId}
              onChange={(e) => setEnvId(e.target.value)}
            >
              {envs.length === 0 && <option value="">（尚无环境，请先在环境配置中新增）</option>}
              {envs.map((env) => (
                <option key={env.id} value={env.id}>
                  {env.name}
                  {env.jenkins_env ? `（Jenkins: ${env.jenkins_env}）` : ""}
                  {env.domain ? ` · ${env.domain}` : " · 未配置域名"}
                </option>
              ))}
            </select>
            <button
              type="button"
              className={btnGhostCls}
              onClick={() => setShowEnvConfig((v) => !v)}
            >
              {showEnvConfig ? "收起环境配置" : "环境配置"}
            </button>
            <button
              type="button"
              className={btnGhostCls}
              disabled={loadingPlan || !envId}
              onClick={() => void loadPlan(envId, mode)}
            >
              {loadingPlan ? "解析中…" : "重新解析"}
            </button>
            <div className="ml-auto flex items-center gap-1.5 rounded border border-ink-700 p-0.5">
              <button
                type="button"
                className={mode === "branch" ? btnCls : "rounded px-2.5 py-1 text-xs text-slate-300 hover:bg-ink-800"}
                onClick={() => setMode("branch")}
              >
                跟随环境分支（最新）
              </button>
              <button
                type="button"
                className={mode === "commit" ? btnCls : "rounded px-2.5 py-1 text-xs text-slate-300 hover:bg-ink-800"}
                onClick={() => setMode("commit")}
              >
                锁定部署 commit（完全一致）
              </button>
            </div>
          </div>

          {showEnvConfig && (
            <div className="space-y-2 rounded border border-ink-700 bg-ink-950/50 p-3">
              <div className="text-[11px] text-slate-400">
                环境配置：名称=下拉显示名；域名供“部署链路”策略做 DNS 解析（可留空）；Jenkins 环境=对应 Jenkins 任务的环境后缀，多个可用逗号分隔（如 hw-prod,prod / test / dev）。
              </div>
              {envEdits.map((row, index) => (
                <div key={row.id || `new-${index}`} className="flex flex-wrap items-center gap-1.5">
                  <input
                    className={`${inputCls} w-32`}
                    placeholder="环境名称（生产/测试）"
                    value={row.name}
                    onChange={(e) =>
                      setEnvEdits((prev) =>
                        prev.map((r, i) => (i === index ? { ...r, name: e.target.value } : r)),
                      )
                    }
                  />
                  <input
                    className={`${inputCls} w-48`}
                    placeholder="域名（可选，如 app.example.com）"
                    value={row.domain}
                    onChange={(e) =>
                      setEnvEdits((prev) =>
                        prev.map((r, i) => (i === index ? { ...r, domain: e.target.value } : r)),
                      )
                    }
                  />
                  <input
                    className={`${inputCls} w-32`}
                    placeholder="Jenkins 环境（hw-prod,prod）"
                    value={row.jenkins_env}
                    onChange={(e) =>
                      setEnvEdits((prev) =>
                        prev.map((r, i) =>
                          i === index ? { ...r, jenkins_env: e.target.value } : r,
                        ),
                      )
                    }
                  />
                  <button
                    type="button"
                    className={btnGhostCls}
                    disabled={busy !== null || !row.name.trim()}
                    onClick={() => void saveEnvRow(row)}
                  >
                    保存
                  </button>
                  <button
                    type="button"
                    className={`${btnGhostCls} text-rose-300`}
                    disabled={busy !== null}
                    onClick={() => void removeEnvRow(row)}
                  >
                    删除
                  </button>
                </div>
              ))}
              <button
                type="button"
                className={btnGhostCls}
                onClick={() =>
                  setEnvEdits((prev) => [
                    ...prev,
                    { id: "", name: "", domain: "", jenkins_env: "" },
                  ])
                }
              >
                + 新增环境
              </button>
            </div>
          )}

          {loadingPlan && !plan && (
            <div className="py-8 text-center text-slate-500">正在解析各策略与链路…</div>
          )}

          {plan && (
            <div className="space-y-2">
              <div className="text-[11px] text-slate-500">
                策略按优先级从上到下匹配；默认选中第一个可用方案（绿色），你也可以点选其他可用方案（蓝色）。不可用方案会标出卡在哪一步。
              </div>
              {plan.strategies.map((s) => {
                const style = strategyStyle(s.status);
                const usable = s.status === "recommended" || s.status === "available";
                const active = s.id === selectedStrategy;
                const resolved = s.targets.filter((t) => t.status === "resolved").length;
                return (
                  <div
                    key={s.id}
                    className={`rounded border p-2.5 ${style.card} ${
                      usable ? "cursor-pointer" : ""
                    } ${active ? "ring-1 ring-sky-400" : ""}`}
                    onClick={() => {
                      if (usable) setSelectedStrategy(s.id);
                    }}
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-xs font-medium text-slate-100">
                        {s.priority}. {s.title}
                      </span>
                      <span className={`rounded px-1.5 py-0.5 text-[10px] ${style.badge}`}>
                        {style.label}
                      </span>
                      <span className="text-[11px] text-slate-400">
                        解析到 {resolved}/{s.targets.length} 个仓库
                      </span>
                      {active && (
                        <span className="ml-auto rounded bg-sky-900/60 px-1.5 py-0.5 text-[10px] text-sky-300">
                          当前选择
                        </span>
                      )}
                    </div>
                    {s.status === "unavailable" && s.unavailable_reason && (
                      <div className="mt-1 text-[11px] text-rose-300">
                        不可用原因：{s.unavailable_reason}
                      </div>
                    )}
                    <div className="mt-2 space-y-1">
                      {s.steps.map((st, idx) => {
                        const ss = stepStyle(st.status);
                        return (
                          <div key={st.key} className="flex items-start gap-1.5">
                            <span
                              className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[10px] font-bold ${ss.tone}`}
                            >
                              {ss.icon}
                            </span>
                            <div className="min-w-0 flex-1">
                              <span className={`${ss.text} font-medium`}>
                                {idx + 1}. {st.title}
                              </span>
                              <span className="ml-1.5 break-all text-slate-400">
                                {st.detail}
                              </span>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {plan && (
            <div className="rounded border border-ink-700 bg-ink-950/40 p-2">
              <button
                type="button"
                className="flex w-full items-center justify-between text-left text-xs text-slate-300"
                onClick={() => setManualOpen((v) => !v)}
              >
                <span>
                  手工分支映射（兜底）：为每个仓库逐个指定当前环境对应的分支
                  {manualDirty && <span className="ml-1 text-amber-300">有未保存修改</span>}
                </span>
                <span className="text-slate-500">{manualOpen ? "收起 ▲" : "展开 ▼"}</span>
              </button>
              {manualOpen && (
                <div className="mt-2 space-y-2">
                  <div className="text-[11px] text-slate-500">
                    填写分支名（如 master / huawei_prod / release/2026-12），留空表示该仓库不参与手动策略；保存后自动重新解析。
                  </div>
                  <div className="grid grid-cols-1 gap-1.5 md:grid-cols-2">
                    {allTargets.map((t) => (
                      <div key={t.repo_id} className="flex items-center gap-2">
                        <span className="w-48 shrink-0 truncate text-slate-300" title={t.repo_path}>
                          {t.repo_name}
                        </span>
                        <input
                          className={`${inputCls} min-w-0 flex-1`}
                          placeholder="环境分支名"
                          value={manualMap[t.repo_id] ?? ""}
                          onChange={(e) => {
                            const value = e.target.value;
                            setManualMap((prev) => ({ ...prev, [t.repo_id]: value }));
                            setManualDirty(true);
                          }}
                        />
                      </div>
                    ))}
                  </div>
                  <div className="flex justify-end">
                    <button
                      type="button"
                      className={btnGhostCls}
                      disabled={busy !== null || !envId || allTargets.length === 0}
                      onClick={() => void saveManual()}
                    >
                      {busy === "manual" ? "保存中…" : "保存映射并重新解析"}
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {strategy && (
            <div className="rounded border border-ink-700">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-ink-700 bg-ink-800/60 px-3 py-1.5">
                <span className="text-xs text-slate-300">
                  预览 · {strategy.title} · 已解析 {resolvedCount}/{strategy.targets.length}
                </span>
                <label className="flex items-center gap-1.5 text-[11px] text-slate-400">
                  <input
                    type="checkbox"
                    checked={discard}
                    onChange={(e) => setDiscard(e.target.checked)}
                  />
                  丢弃已修改工作区（reset --hard HEAD）
                </label>
              </div>
              <div className="max-h-72 overflow-y-auto">
                <table className="w-full text-left text-[11px]">
                  <thead className="sticky top-0 bg-ink-900 text-slate-500">
                    <tr>
                      <th className="px-2 py-1.5 font-medium">仓库</th>
                      <th className="px-2 py-1.5 font-medium">状态</th>
                      <th className="px-2 py-1.5 font-medium">
                        {mode === "branch" ? "目标分支" : "目标 commit"}
                      </th>
                      <th className="px-2 py-1.5 font-medium">当前</th>
                      <th className="px-2 py-1.5 font-medium">说明 / 缺失原因</th>
                    </tr>
                  </thead>
                  <tbody>
                    {strategy.targets.map((t) => (
                      <tr key={t.repo_id} className="border-t border-ink-800/70">
                        <td className="px-2 py-1.5 align-top">
                          <div className="text-slate-200">{t.repo_name}</div>
                          <div className="truncate text-[10px] text-slate-500" title={t.repo_path}>
                            {t.repo_path}
                          </div>
                        </td>
                        <td className="px-2 py-1.5 align-top">
                          {t.status === "resolved" ? (
                            <span className="rounded bg-emerald-900/50 px-1.5 py-0.5 text-emerald-300">
                              已解析
                            </span>
                          ) : (
                            <span className="rounded bg-slate-800 px-1.5 py-0.5 text-slate-400">
                              缺失
                            </span>
                          )}
                          {t.dirty && (
                            <span className="ml-1 rounded bg-amber-900/60 px-1 py-0.5 text-amber-300">
                              脏
                            </span>
                          )}
                        </td>
                        <td className="px-2 py-1.5 align-top font-mono text-sky-300">
                          {mode === "branch" ? (
                            <>
                              <div>{t.branch ?? "-"}</div>
                              {t.commit_sha && (
                                <div className="text-[10px] text-slate-500">
                                  {shortSha(t.commit_sha)}
                                </div>
                              )}
                            </>
                          ) : (
                            <span title={t.commit_sha ?? ""}>{shortSha(t.commit_sha)}</span>
                          )}
                        </td>
                        <td className="px-2 py-1.5 align-top font-mono text-slate-400">
                          <div>{t.current_branch ?? (t.current_head ? "detached" : "-")}</div>
                          <div className="text-[10px] text-slate-500">
                            {shortSha(t.current_head)}
                          </div>
                        </td>
                        <td className="px-2 py-1.5 align-top">
                          {t.status === "resolved" ? (
                            <span className="break-all text-slate-400">{t.detail}</span>
                          ) : (
                            <span className="break-all text-rose-300">
                              {t.reason ?? t.detail ?? "未解析到目标"}
                            </span>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {applyResult && (
            <div className="rounded border border-ink-700 bg-ink-950/60 p-2">
              <div
                className={`mb-1 text-xs font-medium ${
                  applyResult.items.some((i) => !i.ok) ? "text-amber-300" : "text-emerald-300"
                }`}
              >
                {summaryLine}
              </div>
              <div className="max-h-48 space-y-1 overflow-y-auto">
                {applyResult.items.map((item) => (
                  <div key={item.repo_id} className="text-[11px]">
                    <span className={item.ok ? "text-emerald-300" : "text-rose-300"}>
                      {item.ok ? "✓" : "✕"} {item.repo_name}
                    </span>
                    <span className="ml-1.5 text-slate-400">
                      {item.ok
                        ? `${shortSha(item.previous_head)} → ${shortSha(item.new_head)}${
                            item.branch ? `（${item.branch}）` : ""
                          } · ${item.message}`
                        : item.message}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center justify-between gap-2 border-t border-ink-700 px-4 py-2.5">
          <div className="text-[11px] text-slate-500">
            {selectedEnv
              ? `环境「${selectedEnv.name}」· ${
                  mode === "branch" ? "切换到环境分支最新提交" : "切换到该环境部署的确切 commit"
                }· 切换前会先 fetch，并写入执行记录`
              : "请先选择或新增环境"}
          </div>
          <div className="flex items-center gap-2">
            <button type="button" className={btnGhostCls} onClick={onClose}>
              关闭
            </button>
            <button
              type="button"
              className={btnGhostCls}
              disabled={busy !== null || !strategyUsable}
              onClick={() => void runApply(true)}
            >
              {busy === "dry" ? "预演中…" : "预演切换"}
            </button>
            <button
              type="button"
              className={btnCls}
              disabled={busy !== null || !strategyUsable}
              onClick={() => void runApply(false)}
            >
              {busy === "apply" ? "切换中…" : "执行切换"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

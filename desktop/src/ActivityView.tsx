import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatTime } from "./lib/format";
import { btnGhostCls } from "./lib/ui";

interface ActivityRecord {
  id: number;
  ts: number;
  actor: string;
  kind: string;
  target: string;
  command?: string | null;
  ok: boolean;
  exit_code?: number | null;
  summary: string;
}

const KIND_LABELS: Record<string, string> = {
  exec: "执行命令",
  exec_failed: "执行失败",
  policy_denied: "策略拒绝",
  confirmation_required: "等待确认",
  confirmation_denied: "用户拒绝",
  approval_invalid: "审批无效",
  git_fetch: "Git 拉取",
  git_fetch_failed: "Git 拉取失败",
  git_switch: "Git 切换版本",
  git_switch_failed: "Git 切换失败",
};

const ACTOR_LABELS: Record<string, string> = {
  cli: "CLI / AI",
  desktop: "桌面端",
  internal: "内部",
};

const ACTOR_STYLES: Record<string, string> = {
  cli: "bg-sky-900/60 text-sky-300",
  desktop: "bg-emerald-900/60 text-emerald-300",
  internal: "bg-slate-800 text-slate-400",
};

export default function ActivityView() {
  const [records, setRecords] = useState<ActivityRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const list = await invoke<ActivityRecord[]>("list_activity", { limit: 200 });
      setRecords(list);
      setError(null);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 5000);
    return () => window.clearInterval(timer);
  }, [load]);

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex items-center justify-between border-b border-ink-700 bg-ink-900 px-4 py-2">
        <div className="flex items-center gap-3">
          <span className="text-sm font-medium text-slate-200">执行记录</span>
          <span className="text-xs text-slate-500">
            CLI / AI 与桌面端的远程命令、策略拦截与确认请求（最近 200 条，5 秒自动刷新）
          </span>
        </div>
        <button type="button" onClick={() => void load()} className={btnGhostCls} disabled={loading}>
          {loading ? "刷新中…" : "刷新"}
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-4">
        {error && (
          <div className="mb-3 rounded-lg border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
            {error}
          </div>
        )}
        {records.length === 0 ? (
          <div className="rounded-lg border border-ink-700 bg-ink-900 px-4 py-8 text-center text-xs text-slate-500">
            暂无执行记录
          </div>
        ) : (
          <div className="overflow-hidden rounded-lg border border-ink-700">
            <table className="w-full border-collapse text-left text-xs">
              <thead className="bg-ink-900 text-slate-400">
                <tr>
                  <th className="whitespace-nowrap px-3 py-2 font-medium">时间</th>
                  <th className="whitespace-nowrap px-3 py-2 font-medium">来源</th>
                  <th className="whitespace-nowrap px-3 py-2 font-medium">类型</th>
                  <th className="whitespace-nowrap px-3 py-2 font-medium">目标</th>
                  <th className="px-3 py-2 font-medium">命令 / 摘要</th>
                  <th className="whitespace-nowrap px-3 py-2 font-medium">结果</th>
                </tr>
              </thead>
              <tbody>
                {records.map((record) => (
                  <tr key={record.id} className="border-t border-ink-800 align-top hover:bg-ink-900/60">
                    <td className="whitespace-nowrap px-3 py-2 text-slate-400">
                      {formatTime(record.ts)}
                    </td>
                    <td className="whitespace-nowrap px-3 py-2">
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10px] ${
                          ACTOR_STYLES[record.actor] ?? "bg-slate-800 text-slate-400"
                        }`}
                      >
                        {ACTOR_LABELS[record.actor] ?? record.actor}
                      </span>
                    </td>
                    <td className="whitespace-nowrap px-3 py-2 text-slate-300">
                      {KIND_LABELS[record.kind] ?? record.kind}
                    </td>
                    <td className="whitespace-nowrap px-3 py-2 font-mono text-slate-300">
                      {record.target}
                    </td>
                    <td className="max-w-xl px-3 py-2">
                      {record.command && (
                        <div
                          className="truncate font-mono text-slate-200"
                          title={record.command}
                        >
                          {record.command}
                        </div>
                      )}
                      <div className="truncate text-slate-500" title={record.summary}>
                        {record.summary}
                      </div>
                    </td>
                    <td className="whitespace-nowrap px-3 py-2">
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10px] ${
                          record.ok
                            ? "bg-emerald-900/50 text-emerald-300"
                            : "bg-rose-900/50 text-rose-300"
                        }`}
                      >
                        {record.ok ? "成功" : "失败"}
                      </span>
                      {record.exit_code !== null && record.exit_code !== undefined && (
                        <span className="ml-1.5 font-mono text-[10px] text-slate-500">
                          exit {record.exit_code}
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}

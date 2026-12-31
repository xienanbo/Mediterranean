import { useCallback, useEffect, useMemo, useState } from "react";
import { toErrorMessage } from "../api/errors";
import { jenkinsJobBuilds, listJenkinsJobs, listJenkinsServers } from "../api/release";
import type { JenkinsBuild, JenkinsJob, JenkinsServer } from "../api/types";
import { useDataChanged, useResourceChanged } from "../hooks/useDataChanged";
import { formatTime } from "../lib/format";
import { triggerTask } from "../lib/scheduler";
import { btnCls, btnGhostCls, inputCls } from "../lib/ui";
import { useMessageNotifier } from "../MessageCenter";
import { jenkinsGroupKey, jenkinsGroupLabel } from "../resources";
import { cardShellCls as cardCls } from "../ui/Card";

const RESULT_STYLES: Record<string, string> = {
  SUCCESS: "bg-emerald-900/60 text-emerald-300",
  FAILURE: "bg-rose-900/60 text-rose-300",
  UNSTABLE: "bg-amber-900/60 text-amber-300",
  ABORTED: "bg-slate-800 text-slate-400",
};

function shortSha(sha?: string | null): string {
  if (!sha) return "-";
  return sha.slice(0, 10);
}

function formatDuration(ms?: number | null): string {
  if (ms === null || ms === undefined) return "-";
  const sec = Math.round(ms / 1000);
  if (sec < 60) return `${sec} 秒`;
  return `${Math.floor(sec / 60)} 分 ${sec % 60} 秒`;
}

function resultBadge(build: { result?: string | null; building: boolean }) {
  const label = build.building ? "BUILDING" : (build.result ?? "UNKNOWN");
  const style = build.building
    ? "bg-sky-900/60 text-sky-300"
    : (RESULT_STYLES[label] ?? "bg-slate-800 text-slate-300");
  return <span className={`rounded px-1.5 py-0.5 text-[11px] font-medium ${style}`}>{label}</span>;
}

export function JenkinsPanel({
  selectedGroupKey = null,
  selectedJobId = null,
  onSelectJob,
}: {
  selectedGroupKey?: string | null;
  selectedJobId?: string | null;
  onSelectJob?: (jobId: string | null, groupKey: string | null) => void;
}) {
  const notify = useMessageNotifier();
  const pageLabel = "Jenkins";
  const pageId = "jenkins";
  const [servers, setServers] = useState<JenkinsServer[]>([]);
  const [jobs, setJobs] = useState<JenkinsJob[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [jenkinsError, setJenkinsError] = useState<string | null>(null);
  const [filterEnv, setFilterEnv] = useState("");
  const [filterService, setFilterService] = useState("");
  const [search, setSearch] = useState("");
  const [builds, setBuilds] = useState<JenkinsBuild[]>([]);
  const [buildsBusy, setBuildsBusy] = useState(false);

  const envOptions = useMemo(
    () => Array.from(new Set(jobs.map((job) => job.environment).filter((env) => env))).sort(),
    [jobs],
  );

  const loadServers = useCallback(async () => {
    try {
      setServers(await listJenkinsServers());
    } catch (err) {
      setJenkinsError(toErrorMessage(err));
    }
  }, []);

  const loadJobs = useCallback(async () => {
    try {
      const list = await listJenkinsJobs({
        env: filterEnv || null,
        service: filterService || null,
        search: search || null,
      });
      setJobs(list);
      setJenkinsError(null);
    } catch (err) {
      setJenkinsError(toErrorMessage(err));
    }
  }, [filterEnv, filterService, search]);

  useEffect(() => {
    void loadServers();
  }, [loadServers]);

  useEffect(() => {
    void loadJobs();
  }, [loadJobs]);

  // Backend scheduler tasks push invalidation events after refreshing caches.
  useDataChanged(["jenkins"], () => {
    void loadServers();
    void loadJobs();
  });
  useResourceChanged(() => {
    void loadServers();
    void loadJobs();
  });

  useEffect(() => {
    if (!selectedJobId) {
      setBuilds([]);
      return;
    }
    let cancelled = false;
    setBuildsBusy(true);
    setJenkinsError(null);
    void jenkinsJobBuilds(selectedJobId, 15)
      .then((list) => {
        if (!cancelled) setBuilds(list);
      })
      .catch((err) => {
        if (!cancelled) setJenkinsError(toErrorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setBuildsBusy(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedJobId]);

  const runJenkinsAction = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setJenkinsError(null);
    try {
      await action();
    } catch (err) {
      setJenkinsError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const syncJenkins = () =>
    runJenkinsAction("sync", async () => {
      const result = await triggerTask<{ total_jobs: number }>("jenkins.sync", { server: null });
      await loadJobs();
      notify({
        level: "success",
        title: "Jenkins 同步完成",
        summary: `共 ${result.total_jobs} 个任务`,
        page: pageLabel,
        pageId,
        key: "jenkins-sync",
        muteable: true,
      });
    });

  const openBuilds = (job: JenkinsJob) => {
    onSelectJob?.(job.id, jenkinsGroupKey(job));
  };

  const displayedJobs = selectedGroupKey
    ? jobs.filter((job) => jenkinsGroupKey(job) === selectedGroupKey)
    : jobs;
  const selectedJob = selectedJobId ? (jobs.find((job) => job.id === selectedJobId) ?? null) : null;
  const headerTitle = selectedJob
    ? selectedJob.name
    : selectedGroupKey
      ? jenkinsGroupLabel(selectedGroupKey)
      : "Jenkins";

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex items-center justify-between border-b border-ink-700 bg-ink-900 px-4 py-2">
        <span className="truncate text-sm font-medium text-slate-200">{headerTitle}</span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            className={btnCls}
            disabled={busy !== null || servers.length === 0}
            onClick={() => void syncJenkins()}
          >
            {busy === "sync" ? "同步中…" : "同步 Jenkins"}
          </button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto p-4">
        <div className="space-y-3">
          {jenkinsError && (
            <div className="rounded-lg border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
              {jenkinsError}
            </div>
          )}
          {servers.length > 0 && (
            <div className={`${cardCls} p-3`}>
              <div className="mb-2 text-xs font-medium text-slate-300">已配置服务器</div>
              <div className="space-y-1">
                {servers.map((server) => (
                  <div key={server.id} className="text-xs text-slate-300">
                    {server.name} · {server.url} · user={server.username}
                    {!server.verify_tls && " · 不校验证书"}
                  </div>
                ))}
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2">
            <select
              className={`${inputCls} w-32`}
              value={filterEnv}
              onChange={(e) => setFilterEnv(e.target.value)}
            >
              <option value="">全部环境</option>
              {envOptions.map((env) => (
                <option key={env} value={env}>
                  {env}
                </option>
              ))}
            </select>
            <input
              className={`${inputCls} w-40`}
              placeholder="服务（gateway）"
              value={filterService}
              onChange={(e) => setFilterService(e.target.value)}
            />
            <input
              className={`${inputCls} w-48`}
              placeholder="搜索任务名"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <span className="text-xs text-slate-500">已同步 {displayedJobs.length} 个任务</span>
          </div>

          <div className={`${cardCls} overflow-hidden`}>
            <table className="w-full text-left text-xs">
              <thead className="bg-ink-800/80 text-slate-400">
                <tr>
                  <th className="px-3 py-2 font-medium">任务</th>
                  <th className="px-3 py-2 font-medium">服务 / 环境</th>
                  <th className="px-3 py-2 font-medium">上次成功</th>
                  <th className="px-3 py-2 font-medium">上次失败</th>
                  <th className="px-3 py-2 font-medium">上次构建</th>
                  <th className="px-3 py-2 font-medium">耗时</th>
                  <th className="px-3 py-2 font-medium" />
                </tr>
              </thead>
              <tbody>
                {displayedJobs.map((job) => (
                  <tr key={job.id} className="border-t border-ink-800 hover:bg-ink-800/40">
                    <td className="px-3 py-1.5">
                      <span className="text-sky-300">{job.name}</span>
                    </td>
                    <td className="px-3 py-1.5 text-slate-400">
                      {job.service}
                      {job.environment ? ` / ${job.environment}` : ""}
                    </td>
                    <td className="px-3 py-1.5 text-slate-300">
                      {job.last_success_number ? `#${job.last_success_number}` : "-"}
                      {job.last_success_time ? (
                        <span className="ml-2 text-slate-500">
                          {formatTime(job.last_success_time)}
                        </span>
                      ) : null}
                    </td>
                    <td className="px-3 py-1.5 text-slate-300">
                      {job.last_failure_number ? `#${job.last_failure_number}` : "无"}
                    </td>
                    <td className="px-3 py-1.5">
                      {job.last_build_number ? (
                        <span className="flex items-center gap-2">
                          <span className="text-slate-300">#{job.last_build_number}</span>
                          {resultBadge({ result: job.last_build_result, building: false })}
                        </span>
                      ) : (
                        "-"
                      )}
                    </td>
                    <td className="px-3 py-1.5 text-slate-400">
                      {formatDuration(job.last_success_duration_ms ?? job.last_duration_ms)}
                    </td>
                    <td className="px-3 py-1.5 text-right">
                      <button type="button" className={btnGhostCls} onClick={() => openBuilds(job)}>
                        构建记录
                      </button>
                    </td>
                  </tr>
                ))}
                {displayedJobs.length === 0 && (
                  <tr>
                    <td colSpan={7} className="px-3 py-6 text-center text-slate-500">
                      暂无任务：点击左侧顶部「添加资源」添加 Jenkins 后同步
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>

          {selectedJobId && (
            <div className={`${cardCls} p-3`}>
              <div className="mb-2 flex items-center justify-between">
                <span className="text-xs font-medium text-slate-300">
                  {selectedJob?.name ?? selectedJobId.split(":").slice(1).join(":")} 最近构建
                  {buildsBusy ? "（加载中…）" : ""}
                </span>
                <button
                  type="button"
                  className={btnGhostCls}
                  onClick={() => onSelectJob?.(null, selectedGroupKey)}
                >
                  关闭
                </button>
              </div>
              <div className="space-y-2">
                {builds.map((build) => (
                  <div
                    key={build.number}
                    className="rounded border border-ink-700 bg-ink-950/60 p-2 text-xs"
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-medium text-slate-200">#{build.number}</span>
                      {resultBadge(build)}
                      <span className="text-slate-400">
                        {build.timestamp ? formatTime(build.timestamp) : "-"}
                      </span>
                      <span className="text-slate-500">{formatDuration(build.duration_ms)}</span>
                      {build.branch && <span className="text-slate-400">分支 {build.branch}</span>}
                      {build.commit_sha && (
                        <span className="font-mono text-sky-300">{shortSha(build.commit_sha)}</span>
                      )}
                      {build.triggered_by && (
                        <span className="text-slate-500">触发 {build.triggered_by}</span>
                      )}
                    </div>
                    {Object.keys(build.parameters).length > 0 && (
                      <div className="mt-1 flex flex-wrap gap-1.5 text-[11px] text-slate-400">
                        {Object.entries(build.parameters).map(([key, value]) => (
                          <span key={key} className="rounded bg-ink-800 px-1.5 py-0.5">
                            {key}={value}
                          </span>
                        ))}
                      </div>
                    )}
                    {build.changes.length > 0 && (
                      <div className="mt-1 space-y-0.5 text-[11px] text-slate-400">
                        {build.changes.slice(0, 5).map((change, index) => (
                          <div key={index}>
                            <span className="font-mono text-slate-500">
                              {shortSha(change.commit_id)}
                            </span>{" "}
                            {change.author ? `${change.author}: ` : ""}
                            {change.message}
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                ))}
                {!buildsBusy && builds.length === 0 && (
                  <div className="text-xs text-slate-500">暂无构建记录</div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { formatTime } from "./lib/format";
import { btnCls, btnGhostCls, formInputCls, inputCls } from "./lib/ui";
import { useMessageNotifier } from "./MessageCenter";

interface JenkinsServer {
  id: string;
  name: string;
  url: string;
  username: string;
  verify_tls: boolean;
  created_at: number;
}

interface JenkinsJob {
  id: string;
  server_id: string;
  name: string;
  full_name: string;
  url: string;
  color?: string | null;
  service: string;
  environment: string;
  last_build_number?: number | null;
  last_build_result?: string | null;
  last_success_number?: number | null;
  last_success_time?: number | null;
  last_success_duration_ms?: number | null;
  last_failure_number?: number | null;
  last_failure_time?: number | null;
  last_duration_ms?: number | null;
  synced_at: number;
}

interface JenkinsChange {
  commit_id?: string | null;
  author?: string | null;
  message: string;
}

interface JenkinsBuild {
  number: number;
  result?: string | null;
  building: boolean;
  timestamp?: number | null;
  duration_ms?: number | null;
  url?: string | null;
  parameters: Record<string, string>;
  commit_sha?: string | null;
  branch?: string | null;
  triggered_by?: string | null;
  changes: JenkinsChange[];
}

interface GitStatus {
  branch?: string | null;
  head?: string | null;
  subject?: string | null;
  detached: boolean;
  dirty: boolean;
  untracked: boolean;
  changes: string[];
}

interface GitRepo {
  id: string;
  name: string;
  path: string;
  service: string;
  remote: string;
  created_at: number;
  last_fetch_at?: number | null;
  last_fetch_ok?: boolean | null;
  last_fetch_error?: string | null;
}

interface GitRepoView extends GitRepo {
  status?: GitStatus | null;
  error?: string | null;
}

interface GitCommit {
  hash: string;
  short_hash: string;
  author: string;
  timestamp_ms: number;
  subject: string;
}

interface GitFetchReport {
  repo_name: string;
  ok: boolean;
  note: string;
  error?: string | null;
}

interface GitSwitchResult {
  repo_name: string;
  previous_head?: string | null;
  new_head: string;
  source: string;
  job_name?: string | null;
  build_number?: number | null;
  dry_run: boolean;
  subject?: string | null;
}

type Tab = "jenkins" | "git";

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
  const label = build.building ? "BUILDING" : build.result ?? "UNKNOWN";
  const style = build.building
    ? "bg-sky-900/60 text-sky-300"
    : RESULT_STYLES[label] ?? "bg-slate-800 text-slate-300";
  return (
    <span className={`rounded px-1.5 py-0.5 text-[11px] font-medium ${style}`}>{label}</span>
  );
}

export default function ReleaseView() {
  const [tab, setTab] = useState<Tab>("jenkins");
  const notify = useMessageNotifier();

  // ---- Jenkins state ----
  const [servers, setServers] = useState<JenkinsServer[]>([]);
  const [jobs, setJobs] = useState<JenkinsJob[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [jenkinsError, setJenkinsError] = useState<string | null>(null);
  const [showServerForm, setShowServerForm] = useState(false);
  const [serverForm, setServerForm] = useState({
    name: "default",
    url: "",
    username: "",
    token: "",
    verifyTls: true,
  });
  const [filterEnv, setFilterEnv] = useState("");
  const [filterService, setFilterService] = useState("");
  const [search, setSearch] = useState("");
  const [selectedJob, setSelectedJob] = useState<string | null>(null);
  const [builds, setBuilds] = useState<JenkinsBuild[]>([]);
  const [buildsBusy, setBuildsBusy] = useState(false);

  // ---- Git state ----
  const [repos, setRepos] = useState<GitRepoView[]>([]);
  const [gitError, setGitError] = useState<string | null>(null);
  const [showRepoForm, setShowRepoForm] = useState(false);
  const [repoForm, setRepoForm] = useState({ name: "", path: "", service: "", remote: "origin" });
  const [logRepo, setLogRepo] = useState<string | null>(null);
  const [commits, setCommits] = useState<GitCommit[]>([]);
  const [switchRepo, setSwitchRepo] = useState<GitRepoView | null>(null);
  const [switchMode, setSwitchMode] = useState<"env" | "rev">("env");
  const [switchEnv, setSwitchEnv] = useState("");
  const [switchRev, setSwitchRev] = useState("");
  const [switchDiscard, setSwitchDiscard] = useState(false);
  const [switchPreview, setSwitchPreview] = useState<GitSwitchResult | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);

  const envOptions = useMemo(
    () =>
      Array.from(new Set(jobs.map((job) => job.environment).filter((env) => env))).sort(),
    [jobs],
  );

  const loadServers = useCallback(async () => {
    try {
      setServers(await invoke<JenkinsServer[]>("list_jenkins_servers"));
    } catch (err) {
      setJenkinsError(String(err));
    }
  }, []);

  const loadJobs = useCallback(async () => {
    try {
      const list = await invoke<JenkinsJob[]>("list_jenkins_jobs", {
        env: filterEnv || null,
        service: filterService || null,
        search: search || null,
      });
      setJobs(list);
      setJenkinsError(null);
    } catch (err) {
      setJenkinsError(String(err));
    }
  }, [filterEnv, filterService, search]);

  const loadRepos = useCallback(async () => {
    try {
      setRepos(await invoke<GitRepoView[]>("list_git_repos"));
      setGitError(null);
    } catch (err) {
      setGitError(String(err));
    }
  }, []);

  useEffect(() => {
    void loadServers();
    void loadRepos();
  }, [loadServers, loadRepos]);

  useEffect(() => {
    void loadJobs();
  }, [loadJobs]);

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    let unlisten: (() => void) | undefined;
    void listen<GitFetchReport[]>("git-sync-result", (event) => {
      void loadRepos();
      const failures = event.payload.filter((report) => !report.ok);
      if (failures.length > 0) {
        notify({
          level: "error",
          title: "后台 Git 拉取失败",
          summary: failures.map((item) => item.repo_name).join(", "),
          content: failures
            .map((item) => `${item.repo_name}: ${item.error ?? "fetch failed"}`)
            .join("\n"),
          page: "发版与代码",
          pageId: "release",
          key: `git-sync-failed-${failures.map((item) => item.repo_name).join(",")}`,
          muteable: true,
        });
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [loadRepos, notify]);

  const runJenkinsAction = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setJenkinsError(null);
    try {
      await action();
    } catch (err) {
      setJenkinsError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const runGitAction = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setGitError(null);
    try {
      await action();
    } catch (err) {
      setGitError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const submitServer = () =>
    runJenkinsAction("server-add", async () => {
      await invoke("add_jenkins_server", {
        name: serverForm.name,
        url: serverForm.url,
        username: serverForm.username,
        token: serverForm.token,
        verifyTls: serverForm.verifyTls,
      });
      setServerForm({ name: "default", url: "", username: "", token: "", verifyTls: true });
      setShowServerForm(false);
      await loadServers();
    });

  const syncJenkins = () =>
    runJenkinsAction("sync", async () => {
      const result = await invoke<{ total_jobs: number }>("sync_jenkins", { server: null });
      await loadJobs();
      notify({
        level: "success",
        title: "Jenkins 同步完成",
        summary: `共 ${result.total_jobs} 个任务`,
        page: "发版与代码",
        pageId: "release",
        key: "jenkins-sync",
        muteable: true,
      });
    });

  const openBuilds = async (job: JenkinsJob) => {
    setSelectedJob(job.name);
    setBuildsBusy(true);
    setJenkinsError(null);
    try {
      setBuilds(await invoke<JenkinsBuild[]>("jenkins_job_builds", { job: job.name, limit: 15 }));
    } catch (err) {
      setJenkinsError(String(err));
    } finally {
      setBuildsBusy(false);
    }
  };

  const submitRepo = () =>
    runGitAction("repo-add", async () => {
      await invoke("add_git_repo", {
        name: repoForm.name,
        path: repoForm.path,
        service: repoForm.service || null,
        remote: repoForm.remote || null,
      });
      setRepoForm({ name: "", path: "", service: "", remote: "origin" });
      setShowRepoForm(false);
      await loadRepos();
    });

  const fetchRepos = (repo?: string) =>
    runGitAction("fetch", async () => {
      const reports = await invoke<GitFetchReport[]>("fetch_git_repos", { repo: repo ?? null });
      await loadRepos();
      const failures = reports.filter((report) => !report.ok);
      if (failures.length > 0) {
        setGitError(
          failures.map((item) => `${item.repo_name}: ${item.error ?? "fetch failed"}`).join("; "),
        );
      }
    });

  const openLog = async (repo: string) => {
    setLogRepo(repo);
    setBusy("log");
    setGitError(null);
    try {
      setCommits(await invoke<GitCommit[]>("git_repo_log", { repo, limit: 15 }));
    } catch (err) {
      setGitError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const openSwitch = (repo: GitRepoView) => {
    setSwitchRepo(repo);
    setSwitchMode("env");
    setSwitchEnv(envOptions[0] ?? "");
    setSwitchRev("");
    setSwitchDiscard(false);
    setSwitchPreview(null);
    setSwitchError(null);
  };

  const previewSwitch = async () => {
    if (!switchRepo) return;
    setSwitchError(null);
    setSwitchPreview(null);
    setBusy("switch-preview");
    try {
      const result = await invoke<GitSwitchResult>("switch_git_repo", {
        repo: switchRepo.name,
        rev: switchMode === "rev" ? switchRev : null,
        env: switchMode === "env" ? switchEnv : null,
        discard: switchDiscard,
        dryRun: true,
      });
      setSwitchPreview(result);
    } catch (err) {
      setSwitchError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const confirmSwitch = async () => {
    if (!switchRepo) return;
    setSwitchError(null);
    setBusy("switch");
    try {
      await invoke<GitSwitchResult>("switch_git_repo", {
        repo: switchRepo.name,
        rev: switchMode === "rev" ? switchRev : null,
        env: switchMode === "env" ? switchEnv : null,
        discard: switchDiscard,
        dryRun: false,
      });
      setSwitchRepo(null);
      await loadRepos();
    } catch (err) {
      setSwitchError(String(err));
    } finally {
      setBusy(null);
    }
  };

  const cardCls = "rounded-lg border border-ink-700 bg-ink-900/60";

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex items-center justify-between border-b border-ink-700 bg-ink-900 px-4 py-2">
        <div className="flex items-center gap-3">
          <span className="text-sm font-medium text-slate-200">发版与代码</span>
          <div className="flex items-center gap-1 rounded bg-ink-800 p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setTab("jenkins")}
              className={`rounded px-2 py-1 ${
                tab === "jenkins" ? "bg-ink-700 text-sky-300" : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Jenkins 发布
            </button>
            <button
              type="button"
              onClick={() => setTab("git")}
              className={`rounded px-2 py-1 ${
                tab === "git" ? "bg-ink-700 text-sky-300" : "text-slate-400 hover:text-slate-200"
              }`}
            >
              本地代码仓库
            </button>
          </div>
        </div>
        {tab === "jenkins" ? (
          <div className="flex items-center gap-2">
            <button type="button" className={btnGhostCls} onClick={() => setShowServerForm((v) => !v)}>
              {showServerForm ? "收起" : "服务器配置"}
            </button>
            <button
              type="button"
              className={btnCls}
              disabled={busy !== null || servers.length === 0}
              onClick={() => void syncJenkins()}
            >
              {busy === "sync" ? "同步中…" : "同步 Jenkins"}
            </button>
          </div>
        ) : (
          <div className="flex items-center gap-2">
            <button type="button" className={btnGhostCls} onClick={() => setShowRepoForm((v) => !v)}>
              {showRepoForm ? "收起" : "登记仓库"}
            </button>
            <button
              type="button"
              className={btnGhostCls}
              disabled={busy !== null}
              onClick={() => void loadRepos()}
            >
              刷新状态
            </button>
            <button
              type="button"
              className={btnCls}
              disabled={busy !== null || repos.length === 0}
              onClick={() => void fetchRepos()}
            >
              {busy === "fetch" ? "拉取中…" : "全部 Fetch"}
            </button>
          </div>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-auto p-4">
        {tab === "jenkins" ? (
          <div className="space-y-3">
            {jenkinsError && (
              <div className="rounded-lg border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
                {jenkinsError}
              </div>
            )}
            {showServerForm && (
              <div className={`${cardCls} p-3`}>
                <div className="mb-2 text-xs font-medium text-slate-300">添加 Jenkins 服务器</div>
                <div className="grid grid-cols-1 gap-2 md:grid-cols-5">
                  <input
                    className={formInputCls}
                    placeholder="名称（默认 default）"
                    value={serverForm.name}
                    onChange={(e) => setServerForm({ ...serverForm, name: e.target.value })}
                  />
                  <input
                    className={`${formInputCls} md:col-span-2`}
                    placeholder="https://jenkins.example.com"
                    value={serverForm.url}
                    onChange={(e) => setServerForm({ ...serverForm, url: e.target.value })}
                  />
                  <input
                    className={formInputCls}
                    placeholder="用户名"
                    value={serverForm.username}
                    onChange={(e) => setServerForm({ ...serverForm, username: e.target.value })}
                  />
                  <input
                    className={formInputCls}
                    type="password"
                    placeholder="API Token"
                    value={serverForm.token}
                    onChange={(e) => setServerForm({ ...serverForm, token: e.target.value })}
                  />
                </div>
                <div className="mt-2 flex items-center justify-between">
                  <label className="flex items-center gap-2 text-xs text-slate-400">
                    <input
                      type="checkbox"
                      checked={serverForm.verifyTls}
                      onChange={(e) =>
                        setServerForm({ ...serverForm, verifyTls: e.target.checked })
                      }
                    />
                    校验 TLS 证书（自签证书可取消）
                  </label>
                  <button
                    type="button"
                    className={btnCls}
                    disabled={busy !== null || !serverForm.url || !serverForm.username || !serverForm.token}
                    onClick={() => void submitServer()}
                  >
                    保存
                  </button>
                </div>
                <div className="mt-2 text-[11px] text-slate-500">
                  令牌仅保存在本地加密库，不会回显，也不暴露给 AI / CLI 调用方。
                </div>
              </div>
            )}

            {servers.length > 0 && (
              <div className={`${cardCls} p-3`}>
                <div className="mb-2 text-xs font-medium text-slate-300">已配置服务器</div>
                <div className="space-y-1">
                  {servers.map((server) => (
                    <div key={server.id} className="flex items-center justify-between text-xs">
                      <span className="text-slate-300">
                        {server.name} · {server.url} · user={server.username}
                        {!server.verify_tls && " · 不校验证书"}
                      </span>
                      <div className="flex gap-1">
                        <button
                          type="button"
                          className={btnGhostCls}
                          disabled={busy !== null}
                          onClick={() =>
                            void runJenkinsAction("test", async () => {
                              const info = await invoke<string>("test_jenkins_server", {
                                server: server.name,
                              });
                              notify({
                                level: "success",
                                title: "Jenkins 连接正常",
                                summary: info,
                                page: "发版与代码",
                                pageId: "release",
                                key: "jenkins-test",
                              });
                            })
                          }
                        >
                          测试
                        </button>
                        <button
                          type="button"
                          className={btnGhostCls}
                          disabled={busy !== null}
                          onClick={() =>
                            void runJenkinsAction("remove", async () => {
                              await invoke("remove_jenkins_server", { server: server.name });
                              await loadServers();
                              await loadJobs();
                            })
                          }
                        >
                          删除
                        </button>
                      </div>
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
              <span className="text-xs text-slate-500">已同步 {jobs.length} 个任务</span>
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
                  {jobs.map((job) => (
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
                        <button
                          type="button"
                          className={btnGhostCls}
                          onClick={() => void openBuilds(job)}
                        >
                          构建记录
                        </button>
                      </td>
                    </tr>
                  ))}
                  {jobs.length === 0 && (
                    <tr>
                      <td colSpan={7} className="px-3 py-6 text-center text-slate-500">
                        暂无任务：先配置 Jenkins 服务器并点击“同步 Jenkins”
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>

            {selectedJob && (
              <div className={`${cardCls} p-3`}>
                <div className="mb-2 flex items-center justify-between">
                  <span className="text-xs font-medium text-slate-300">
                    {selectedJob} 最近构建{buildsBusy ? "（加载中…）" : ""}
                  </span>
                  <button
                    type="button"
                    className={btnGhostCls}
                    onClick={() => setSelectedJob(null)}
                  >
                    关闭
                  </button>
                </div>
                <div className="space-y-2">
                  {builds.map((build) => (
                    <div key={build.number} className="rounded border border-ink-700 bg-ink-950/60 p-2 text-xs">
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
        ) : (
          <div className="space-y-3">
            {gitError && (
              <div className="rounded-lg border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
                {gitError}
              </div>
            )}
            {showRepoForm && (
              <div className={`${cardCls} p-3`}>
                <div className="mb-2 text-xs font-medium text-slate-300">登记本地仓库</div>
                <div className="grid grid-cols-1 gap-2 md:grid-cols-4">
                  <input
                    className={formInputCls}
                    placeholder="名称（如 gateway）"
                    value={repoForm.name}
                    onChange={(e) => setRepoForm({ ...repoForm, name: e.target.value })}
                  />
                  <input
                    className={`${formInputCls} md:col-span-2`}
                    placeholder="路径（D:\workspace\gateway）"
                    value={repoForm.path}
                    onChange={(e) => setRepoForm({ ...repoForm, path: e.target.value })}
                  />
                  <input
                    className={formInputCls}
                    placeholder="Jenkins 服务名（默认=名称）"
                    value={repoForm.service}
                    onChange={(e) => setRepoForm({ ...repoForm, service: e.target.value })}
                  />
                </div>
                <div className="mt-2 flex items-center justify-end">
                  <button
                    type="button"
                    className={btnCls}
                    disabled={busy !== null || !repoForm.name || !repoForm.path}
                    onClick={() => void submitRepo()}
                  >
                    保存
                  </button>
                </div>
                <div className="mt-1 text-[11px] text-slate-500">
                  只登记已存在的本地 git 仓库；程序运行期间每 5 分钟自动 fetch，干净分支自动快进。
                </div>
              </div>
            )}

            {repos.map((repo) => {
              const status = repo.status;
              return (
                <div key={repo.id} className={`${cardCls} p-3`}>
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2 text-sm">
                        <span className="font-medium text-slate-200">{repo.name}</span>
                        {status?.branch ? (
                          <span className="rounded bg-sky-900/50 px-1.5 py-0.5 text-[11px] text-sky-300">
                            {status.branch}
                          </span>
                        ) : (
                          <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-400">
                            detached
                          </span>
                        )}
                        {status?.dirty && (
                          <span className="rounded bg-amber-900/60 px-1.5 py-0.5 text-[11px] text-amber-300">
                            有未提交修改
                          </span>
                        )}
                        {status?.untracked && (
                          <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-400">
                            有未跟踪文件
                          </span>
                        )}
                      </div>
                      <div className="mt-1 truncate text-[11px] text-slate-500">{repo.path}</div>
                      <div className="mt-1 text-xs text-slate-400">
                        {status?.head ? (
                          <>
                            <span className="font-mono text-sky-300">{shortSha(status.head)}</span>{" "}
                            {status.subject ?? ""}
                          </>
                        ) : repo.error ? (
                          <span className="text-rose-300">{repo.error}</span>
                        ) : (
                          "（空仓库）"
                        )}
                      </div>
                      <div className="mt-1 text-[11px] text-slate-500">
                        service={repo.service} · remote={repo.remote} · 上次 fetch：
                        {repo.last_fetch_at ? formatTime(repo.last_fetch_at) : "从未"}
                        {repo.last_fetch_ok === false && (
                          <span className="text-rose-300"> 失败：{repo.last_fetch_error}</span>
                        )}
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        className={btnGhostCls}
                        disabled={busy !== null}
                        onClick={() => void fetchRepos(repo.name)}
                      >
                        Fetch
                      </button>
                      <button
                        type="button"
                        className={btnGhostCls}
                        disabled={busy !== null}
                        onClick={() => void openLog(repo.name)}
                      >
                        提交记录
                      </button>
                      <button
                        type="button"
                        className={btnCls}
                        disabled={busy !== null}
                        onClick={() => openSwitch(repo)}
                      >
                        切换版本
                      </button>
                      <button
                        type="button"
                        className={btnGhostCls}
                        disabled={busy !== null}
                        onClick={() =>
                          void runGitAction("remove", async () => {
                            await invoke("remove_git_repo", { name: repo.name });
                            await loadRepos();
                          })
                        }
                      >
                        移除
                      </button>
                    </div>
                  </div>
                  {status && status.changes.length > 0 && (
                    <div className="mt-2 max-h-24 overflow-auto rounded bg-ink-950/60 p-2 font-mono text-[11px] text-slate-400">
                      {status.changes.map((line, index) => (
                        <div key={index}>{line}</div>
                      ))}
                    </div>
                  )}
                  {logRepo === repo.name && (
                    <div className="mt-2 rounded border border-ink-700 bg-ink-950/60 p-2">
                      <div className="mb-1 flex items-center justify-between text-[11px] text-slate-400">
                        <span>最近提交</span>
                        <button
                          type="button"
                          className={btnGhostCls}
                          onClick={() => setLogRepo(null)}
                        >
                          关闭
                        </button>
                      </div>
                      {commits.map((commit) => (
                        <div key={commit.hash} className="flex gap-2 truncate text-[11px]">
                          <span className="font-mono text-sky-300">{commit.short_hash}</span>
                          <span className="text-slate-500">{commit.author}</span>
                          <span className="truncate text-slate-300">{commit.subject}</span>
                          <span className="ml-auto shrink-0 text-slate-500">
                            {formatTime(commit.timestamp_ms)}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
            {repos.length === 0 && (
              <div className={`${cardCls} p-6 text-center text-xs text-slate-500`}>
                暂无仓库：点击右上角“登记仓库”添加本机 git 仓库路径
              </div>
            )}
          </div>
        )}
      </div>

      {switchRepo && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
          <div className="w-full max-w-lg rounded-lg border border-ink-600 bg-ink-900 p-4 shadow-xl">
            <div className="mb-3 text-sm font-medium text-slate-200">
              切换版本 · {switchRepo.name}
            </div>
            <div className="mb-3 flex gap-2 text-xs">
              <button
                type="button"
                className={switchMode === "env" ? btnCls : btnGhostCls}
                onClick={() => {
                  setSwitchMode("env");
                  setSwitchPreview(null);
                }}
              >
                按环境最后成功发布
              </button>
              <button
                type="button"
                className={switchMode === "rev" ? btnCls : btnGhostCls}
                onClick={() => {
                  setSwitchMode("rev");
                  setSwitchPreview(null);
                }}
              >
                按 commit / ref
              </button>
            </div>
            {switchMode === "env" ? (
              <div className="space-y-2">
                <input
                  className={formInputCls}
                  list="mediterranean-env-options"
                  placeholder="环境（如 dev / test / prod / hw-prod）"
                  value={switchEnv}
                  onChange={(e) => {
                    setSwitchEnv(e.target.value);
                    setSwitchPreview(null);
                  }}
                />
                <datalist id="mediterranean-env-options">
                  {envOptions.map((env) => (
                    <option key={env} value={env} />
                  ))}
                </datalist>
                <div className="text-[11px] text-slate-500">
                  使用 Jenkins 任务 {switchRepo.service}-{switchEnv || "<env>"} 最近一次成功构建的 commit。
                </div>
              </div>
            ) : (
              <input
                className={formInputCls}
                placeholder="完整 commit SHA 或可解析的 ref"
                value={switchRev}
                onChange={(e) => {
                  setSwitchRev(e.target.value);
                  setSwitchPreview(null);
                }}
              />
            )}
            <label className="mt-3 flex items-center gap-2 text-xs text-slate-400">
              <input
                type="checkbox"
                checked={switchDiscard}
                onChange={(e) => {
                  setSwitchDiscard(e.target.checked);
                  setSwitchPreview(null);
                }}
              />
              丢弃已跟踪文件的未提交修改（reset --hard HEAD，未跟踪文件保留）
            </label>
            {switchError && (
              <div className="mt-3 rounded border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
                {switchError}
              </div>
            )}
            {switchPreview && (
              <div className="mt-3 rounded border border-ink-700 bg-ink-950/60 p-2 text-xs text-slate-300">
                <div>
                  目标 commit：<span className="font-mono text-sky-300">{switchPreview.new_head}</span>
                </div>
                <div>
                  当前 HEAD：<span className="font-mono">{switchPreview.previous_head ?? "-"}</span>
                </div>
                <div>
                  来源：{switchPreview.source === "jenkins"
                    ? `Jenkins ${switchPreview.job_name ?? ""} #${switchPreview.build_number ?? ""}`
                    : "手动指定 rev"}
                </div>
                {switchPreview.subject && <div>主题：{switchPreview.subject}</div>}
              </div>
            )}
            <div className="mt-4 flex items-center justify-end gap-2">
              <button type="button" className={btnGhostCls} onClick={() => setSwitchRepo(null)}>
                取消
              </button>
              <button
                type="button"
                className={btnGhostCls}
                disabled={busy !== null || (switchMode === "env" ? !switchEnv : !switchRev)}
                onClick={() => void previewSwitch()}
              >
                {busy === "switch-preview" ? "解析中…" : "预演"}
              </button>
              <button
                type="button"
                className={btnCls}
                disabled={
                  busy !== null ||
                  !switchPreview ||
                  (switchMode === "env" ? !switchEnv : !switchRev)
                }
                onClick={() => void confirmSwitch()}
              >
                {busy === "switch" ? "切换中…" : "确认切换"}
              </button>
            </div>
            <div className="mt-2 text-[11px] text-slate-500">
              切换会进入 detached HEAD；先预演确认目标后再切换。该操作会写入执行记录。
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

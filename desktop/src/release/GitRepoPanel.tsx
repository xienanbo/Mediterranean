import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { toErrorMessage } from "../api/errors";
import {
  gitRepoLog,
  listGitRepoCommitCounts,
  listGitRepoStatuses,
  listJenkinsJobs,
  listGitRepos,
  switchGitRepo,
} from "../api/release";
import type { GitCommit, GitFetchReport, GitRepoView, GitSwitchResult } from "../api/types";
import { useDataChanged, useResourceChanged } from "../hooks/useDataChanged";
import { formatTime } from "../lib/format";
import { triggerTask } from "../lib/scheduler";
import { btnCls, btnGhostCls, formInputCls } from "../lib/ui";
import { useMessageNotifier } from "../MessageCenter";
import { GitEnvDialog } from "../gitlab/GitEnvDialog";
import { notifyResourcesChanged } from "../lib/resourceEvents";
import { cardShellCls as cardCls } from "../ui/Card";

function shortSha(sha?: string | null): string {
  if (!sha) return "-";
  return sha.slice(0, 10);
}

export function GitRepoPanel({ selectedRepoId = null }: { selectedRepoId?: string | null }) {
  const notify = useMessageNotifier();
  const [repos, setRepos] = useState<GitRepoView[]>([]);
  const [repoCommitCounts, setRepoCommitCounts] = useState<Record<string, number>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [gitError, setGitError] = useState<string | null>(null);
  const [logRepo, setLogRepo] = useState<string | null>(null);
  const [commits, setCommits] = useState<GitCommit[]>([]);
  const [switchRepo, setSwitchRepo] = useState<GitRepoView | null>(null);
  const [switchMode, setSwitchMode] = useState<"env" | "rev">("env");
  const [switchEnv, setSwitchEnv] = useState("");
  const [switchRev, setSwitchRev] = useState("");
  const [switchDiscard, setSwitchDiscard] = useState(false);
  const [switchPreview, setSwitchPreview] = useState<GitSwitchResult | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);
  const [showEnvDialog, setShowEnvDialog] = useState(false);
  const [envOptions, setEnvOptions] = useState<string[]>([]);
  useEffect(() => {
    void listJenkinsJobs({ env: null, service: null, search: null })
      .then((list) =>
        setEnvOptions(
          Array.from(new Set(list.map((job) => job.environment).filter((env) => env))).sort(),
        ),
      )
      .catch(() => {});
  }, []);

  const loadRepoStatuses = useCallback(async () => {
    try {
      const list = await listGitRepoStatuses();
      setRepos(list);
    } catch {
      /* status enrichment is best-effort */
    }
  }, []);

  const loadRepoCommitCounts = useCallback(async () => {
    try {
      const list = await listGitRepoCommitCounts();
      const counts: Record<string, number> = {};
      for (const item of list) counts[item.repo_id] = item.commits;
      setRepoCommitCounts(counts);
    } catch {
      /* best-effort sorting enrichment */
    }
  }, []);

  const loadRepos = useCallback(async () => {
    try {
      // Fast path: render from the store immediately, enrich statuses in the
      // background so opening the GitLab page is instant.
      setRepos(await listGitRepos());
      setGitError(null);
      void loadRepoStatuses();
    } catch (err) {
      setGitError(toErrorMessage(err));
    }
  }, [loadRepoStatuses]);

  useEffect(() => {
    void loadRepos();
    void loadRepoCommitCounts();
  }, [loadRepos, loadRepoCommitCounts]);

  // Backend scheduler tasks push invalidation events after refreshing caches.
  useDataChanged(["gitlab", "git.fetch"], () => {
    void loadRepos();
    void loadRepoCommitCounts();
  });
  useResourceChanged(() => {
    void loadRepos();
    void loadRepoCommitCounts();
  });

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
          page: "GitLab",
          pageId: "gitlab",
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

  const runGitAction = async (key: string, action: () => Promise<void>) => {
    setBusy(key);
    setGitError(null);
    try {
      await action();
    } catch (err) {
      setGitError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const fetchRepos = (repo?: string) =>
    runGitAction("fetch", async () => {
      const reports = await triggerTask<GitFetchReport[]>("git.fetch", { repo: repo ?? null });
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
      setCommits(await gitRepoLog(repo, 15));
    } catch (err) {
      setGitError(toErrorMessage(err));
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
      const result = await switchGitRepo({
        repo: switchRepo.name,
        rev: switchMode === "rev" ? switchRev : null,
        env: switchMode === "env" ? switchEnv : null,
        discard: switchDiscard,
        dryRun: true,
      });
      setSwitchPreview(result);
    } catch (err) {
      setSwitchError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const confirmSwitch = async () => {
    if (!switchRepo) return;
    setSwitchError(null);
    setBusy("switch");
    try {
      await switchGitRepo({
        repo: switchRepo.name,
        rev: switchMode === "rev" ? switchRev : null,
        env: switchMode === "env" ? switchEnv : null,
        discard: switchDiscard,
        dryRun: false,
      });
      setSwitchRepo(null);
      await loadRepos();
    } catch (err) {
      setSwitchError(toErrorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  const sortedRepos = useMemo(
    () =>
      repos.slice().sort((a, b) => {
        const ca = repoCommitCounts[a.id];
        const cb = repoCommitCounts[b.id];
        if (ca !== undefined && cb !== undefined && ca !== cb) return cb - ca;
        if (ca !== undefined && cb === undefined) return -1;
        if (ca === undefined && cb !== undefined) return 1;
        return a.name.localeCompare(b.name);
      }),
    [repos, repoCommitCounts],
  );
  const displayedRepos = selectedRepoId
    ? sortedRepos.filter((repo) => repo.id === selectedRepoId)
    : sortedRepos;
  const selectedRepo = selectedRepoId
    ? (repos.find((repo) => repo.id === selectedRepoId) ?? null)
    : null;
  const headerTitle = selectedRepo ? selectedRepo.name : "GitLab";

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex items-center justify-between border-b border-ink-700 bg-ink-900 px-4 py-2">
        <span className="truncate text-sm font-medium text-slate-200">{headerTitle}</span>
        <div className="flex items-center gap-2">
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
          <button
            type="button"
            className={btnCls}
            disabled={busy !== null || repos.length === 0}
            onClick={() => setShowEnvDialog(true)}
          >
            切换代码环境
          </button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-auto p-4">
        <div className="space-y-3">
          {gitError && (
            <div className="rounded-lg border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
              {gitError}
            </div>
          )}
          {displayedRepos.map((repo) => {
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
          {displayedRepos.length === 0 && (
            <div className={`${cardCls} p-6 text-center text-xs text-slate-500`}>
              暂无仓库：点击左侧顶部「添加资源」添加 GitLab 账号并同步项目
            </div>
          )}
        </div>
      </div>

      {showEnvDialog && (
        <GitEnvDialog
          onClose={() => setShowEnvDialog(false)}
          onApplied={() => {
            void loadRepos();
            notifyResourcesChanged();
          }}
        />
      )}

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
                  使用 Jenkins 任务 {switchRepo.service}-{switchEnv || "<env>"} 最近一次成功构建的
                  commit。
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
                  目标 commit：
                  <span className="font-mono text-sky-300">{switchPreview.new_head}</span>
                </div>
                <div>
                  当前 HEAD：<span className="font-mono">{switchPreview.previous_head ?? "-"}</span>
                </div>
                <div>
                  来源：
                  {switchPreview.source === "jenkins"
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

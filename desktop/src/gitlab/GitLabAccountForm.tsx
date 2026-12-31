import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { toErrorMessage } from "../api/errors";
import {
  addGitLabAccount,
  testGitLabAccountDraft,
  updateGitLabAccount,
} from "../api/release";
import { triggerTask } from "../lib/scheduler";
import { formInputCls } from "../lib/ui";
import type {
  GitLabAccountInfo,
  GitLabSyncProgress,
  GitLabSyncResult,
} from "../resources";

export function GitLabAccountForm({
  mode = "add",
  account,
  onSaved,
  onCancel,
  embedded = false,
  formId,
  testNonce = 0,
  onActionState,
}: {
  mode?: "add" | "edit";
  account?: GitLabAccountInfo;
  onSaved: (
    account: GitLabAccountInfo,
    sync?: GitLabSyncResult,
    syncError?: string,
  ) => void | Promise<void>;
  onCancel: () => void;
  embedded?: boolean;
  formId?: string;
  testNonce?: number;
  onActionState?: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const [name, setName] = useState(account?.name ?? "default");
  const [url, setUrl] = useState(account?.url ?? "");
  const [token, setToken] = useState("");
  const [localDir, setLocalDir] = useState(account?.local_dir ?? "");
  const [verifyTls, setVerifyTls] = useState(account?.verify_tls ?? true);
  const [error, setError] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<string | null>(null);
  const [testError, setTestError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<GitLabSyncProgress | null>(null);

  useEffect(() => {
    onActionState?.({ busy, testing });
  }, [busy, testing, onActionState]);

  useEffect(() => {
    if (embedded && testNonce > 0) void testConnection();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [testNonce]);

  async function testConnection() {
    setTestError(null);
    setTestResult(null);
    if (!url.trim()) {
      setTestError("请填写 GitLab 地址");
      return;
    }
    if (!isEdit && !token.trim()) {
      setTestError("请填写 Access Token");
      return;
    }
    setTesting(true);
    try {
      const message = await testGitLabAccountDraft({
        existingId: isEdit && account ? account.id : null,
        url: url.trim(),
        token: token.trim() ? token.trim() : null,
        verifyTls,
      });
      setTestResult(message);
    } catch (err) {
      setTestError(toErrorMessage(err));
    } finally {
      setTesting(false);
    }
  }

  async function pickDirectory() {
    setError(null);
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "选择本地目录",
      });
      if (typeof selected === "string") {
        setLocalDir(selected);
      }
    } catch (err) {
      setError(String(err));
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setProgress(null);
    if (!isEdit && !token.trim()) {
      setError("请填写 Access Token");
      return;
    }
    if (!localDir.trim()) {
      setError("请填写本地目录");
      return;
    }
    setBusy(true);
    try {
      let saved: GitLabAccountInfo;
      if (isEdit && account) {
        saved = await updateGitLabAccount({
          accountRef: account.id,
          name: name.trim() || "default",
          url: url.trim(),
          token: token.trim() ? token.trim() : null,
          localDir: localDir.trim(),
          verifyTls,
        });
      } else {
        saved = await addGitLabAccount({
          name: name.trim() || "default",
          url: url.trim(),
          token: token.trim(),
          localDir: localDir.trim(),
          verifyTls,
        });
      }
      let sync: GitLabSyncResult | undefined;
      let syncError: string | undefined;
      let unlisten: (() => void) | undefined;
      try {
        unlisten = await listen<GitLabSyncProgress>("gitlab://sync-progress", (event) => {
          if (event.payload.account_id === saved.id) {
            setProgress(event.payload);
          }
        });
        const outcome = await triggerTask<{
          results: GitLabSyncResult[];
          errors: string[];
        }>("gitlab.sync", { accountId: saved.id });
        sync = outcome.results?.[0];
        if (outcome.errors && outcome.errors.length > 0) {
          syncError = outcome.errors.join("; ");
        }
      } catch (err) {
        syncError = toErrorMessage(err);
      } finally {
        unlisten?.();
      }
      await onSaved(saved, sync, syncError);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form id={formId} onSubmit={submit} className="space-y-2 text-sm">
      <input
        className={formInputCls}
        placeholder="名称（默认 default）"
        value={name}
        onChange={(e) => setName(e.target.value)}
      />
      <input
        className={formInputCls}
        placeholder="https://gitlab.example.com"
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        type="password"
        placeholder={
          isEdit
            ? "Access Token（留空保持不变）"
            : "Access Token（需要 api 与 read_repository 权限，加密存储）"
        }
        value={token}
        onChange={(e) => setToken(e.target.value)}
        required={!isEdit}
      />
      <div className="flex gap-2">
        <input
          className={`${formInputCls} min-w-0 flex-1`}
          placeholder="本地目录（如 D:\\workspace\\gitlab）"
          value={localDir}
          onChange={(e) => setLocalDir(e.target.value)}
          required
        />
        <button
          type="button"
          onClick={() => void pickDirectory()}
          disabled={busy || testing}
          className="shrink-0 rounded border border-ink-600 px-3 py-1 text-xs text-slate-300 hover:bg-ink-800 disabled:opacity-50"
          title="浏览选择本地目录"
        >
          浏览…
        </button>
      </div>
      <label className="flex items-center gap-2 text-xs text-slate-400">
        <input
          type="checkbox"
          checked={verifyTls}
          onChange={(e) => setVerifyTls(e.target.checked)}
        />
        校验 TLS 证书（自签证书可取消）
      </label>
      <div className="text-[10px] leading-relaxed text-slate-500">
        保存后会列出该账号可见的所有 GitLab 项目并克隆到本地目录；目录中已有的 Git
        项目会自动纳入管理，不会报错也不会覆盖。令牌仅保存在本地加密库，不会回显。
      </div>
      {progress && (
        <div className="rounded border border-ink-700 bg-ink-950/70 p-2 text-xs">
          <div className="flex items-center justify-between gap-2">
            <span className="min-w-0 truncate text-sky-300">
              {progress.message}
            </span>
            <span className="shrink-0 text-[10px] text-slate-500">
              {progress.phase === "listing"
                ? "读取中…"
                : progress.total > 0
                  ? `${Math.min(progress.processed, progress.total)}/${progress.total}`
                  : ""}
            </span>
          </div>
          <div className="mt-1.5 h-1.5 overflow-hidden rounded bg-ink-800">
            {progress.phase === "listing" ? (
              <div className="h-full w-full animate-pulse bg-sky-500/60" />
            ) : (
              <div
                className="h-full bg-sky-500 transition-all"
                style={{
                  width: `${
                    progress.phase === "done"
                      ? 100
                      : progress.total > 0
                        ? Math.min(
                            100,
                            Math.round((progress.processed / progress.total) * 100),
                          )
                        : 0
                  }%`,
                }}
              />
            )}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[10px] text-slate-500">
            <span>新克隆 {progress.cloned}</span>
            <span>纳入已有 {progress.adopted}</span>
            <span>失败 {progress.failed}</span>
            {progress.current && (
              <span className="min-w-0 truncate">当前：{progress.current}</span>
            )}
          </div>
        </div>
      )}
      {testError && (
        <div className="rounded border border-rose-800 bg-rose-950/40 px-2 py-1 text-xs text-rose-300 break-all whitespace-pre-wrap">
          连接失败：{testError}
        </div>
      )}
      {testResult && (
        <div className="rounded border border-emerald-800 bg-emerald-950/40 px-2 py-1 text-xs text-emerald-300 break-all">
          {testResult}
        </div>
      )}
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
      {!embedded && (
        <div className="flex items-center justify-between gap-2 pt-1">
          <button
            type="button"
            onClick={testConnection}
            disabled={testing || busy}
            className="rounded border border-sky-600 px-3 py-1 text-sky-300 hover:bg-ink-800 disabled:opacity-50"
          >
            {testing ? "测试中…" : "测试连接"}
          </button>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={onCancel}
              className="rounded border border-ink-600 px-3 py-1 text-slate-300 hover:bg-ink-800"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={busy || testing}
              className="rounded bg-sky-600 px-3 py-1 text-white hover:bg-sky-500 disabled:opacity-50"
            >
              {busy ? "保存中…" : "保存"}
            </button>
          </div>
        </div>
      )}
    </form>
  );
}

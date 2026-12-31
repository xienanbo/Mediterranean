import { useEffect, useState } from "react";
import {
  addRegistrySource,
  testRegistrySourceDraft,
  updateRegistrySource,
} from "../api/registry";
import { toErrorMessage } from "../api/errors";
import { formInputCls } from "../lib/ui";
import type { RegistrySource } from "./model";

export function RegistrySourceForm({
  mode,
  source,
  onSaved,
  onCancel,
  embedded = false,
  formId,
  testNonce = 0,
  onActionState,
}: {
  mode: "add" | "edit";
  source?: RegistrySource;
  onSaved: (source: RegistrySource) => void | Promise<void>;
  onCancel: () => void;
  embedded?: boolean;
  formId?: string;
  testNonce?: number;
  onActionState?: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const [name, setName] = useState(source?.name ?? "");
  const [provider, setProvider] = useState(source?.provider ?? "nacos");
  const [serverUrl, setServerUrl] = useState(
    source?.server_url ?? "http://127.0.0.1:8848",
  );
  const [username, setUsername] = useState(source?.username ?? "");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<string | null>(null);
  const [testError, setTestError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [busy, setBusy] = useState(false);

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
    if (!serverUrl.trim()) {
      setTestError("请填写服务地址");
      return;
    }
    if (!isEdit && username.trim() && !password) {
      setTestError("填写了用户名时需要填写密码");
      return;
    }
    setTesting(true);
    try {
      const message = await testRegistrySourceDraft({
        existingId: isEdit && source ? source.id : null,
        provider,
        serverUrl,
        username,
        password: password ? password : null,
      });
      setTestResult(message);
    } catch (err) {
      setTestError(toErrorMessage(err));
    } finally {
      setTesting(false);
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (!isEdit && username.trim() && !password) {
      setError("填写了用户名时需要填写密码");
      return;
    }
    setBusy(true);
    try {
      let saved: RegistrySource;
      if (isEdit && source) {
        saved = await updateRegistrySource({
          sourceRef: source.id,
          name,
          provider,
          serverUrl,
          username,
          password: password ? password : null,
        });
      } else {
        saved = await addRegistrySource({
          name,
          provider,
          serverUrl,
          username: username.trim() ? username : null,
          password: password ? password : null,
        });
      }
      await onSaved(saved);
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
        placeholder="名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <select
        className={formInputCls}
        value={provider}
        onChange={(e) => setProvider(e.target.value)}
      >
        <option value="nacos">Nacos (nacos)</option>
      </select>
      <input
        className={formInputCls}
        placeholder="服务地址，如 http://127.0.0.1:8848"
        value={serverUrl}
        onChange={(e) => setServerUrl(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        placeholder="用户名（可选，Nacos 开启鉴权时填写）"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
      />
      <input
        className={formInputCls}
        type="password"
        placeholder={
          isEdit
            ? "密码（留空保持不变；清空用户名可取消鉴权）"
            : "密码（可选，加密存储）"
        }
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      <div className="text-[10px] text-slate-500">
        一个条目就是一个注册中心连接；同步时会自动发现全部命名空间与分组，无需逐个命名空间添加。
      </div>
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

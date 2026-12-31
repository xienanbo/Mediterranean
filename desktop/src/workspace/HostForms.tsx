import { useEffect, useState } from "react";
import { addHost, testHostDraft, updateHost } from "../api/hosts";
import { toErrorMessage } from "../api/errors";
import { parseTags } from "../lib/format";
import type { Host } from "./types";

export function HostForm({
  mode,
  host,
  onSaved,
  onCancel,
  embedded = false,
  formId,
  testNonce = 0,
  onActionState,
}: {
  mode: "add" | "edit";
  host?: Host;
  onSaved: (host: Host) => void | Promise<void>;
  onCancel: () => void;
  embedded?: boolean;
  formId?: string;
  testNonce?: number;
  onActionState?: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const currentAuthType = host?.auth?.type;
  const [name, setName] = useState(host?.name ?? "");
  const [address, setAddress] = useState(host?.address ?? "");
  const [port, setPort] = useState(String(host?.port ?? 22));
  const [username, setUsername] = useState(host?.username ?? "root");
  const [password, setPassword] = useState("");
  const [identityFile, setIdentityFile] = useState(
    host?.auth?.type === "private_key" ? host.auth.path ?? "" : "",
  );
  const [passphrase, setPassphrase] = useState("");
  const [tags, setTags] = useState(host?.tags.join(", ") ?? "");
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

  function credentialPayload():
    | { password: string | null; identityFile: string | null; passphrase: string | null }
    | string {
    const pwd = password.trim();
    const key = identityFile.trim();
    if (isEdit) {
      // Entering a password switches the host to password auth; leaving both
      // credential fields untouched keeps the stored credential.
      if (pwd) {
        return { password: pwd, identityFile: null, passphrase: null };
      }
      return {
        password: null,
        identityFile: key ? key : null,
        passphrase: passphrase ? passphrase : null,
      };
    }
    if (pwd && key) return "密码与私钥路径二选一";
    if (!pwd && !key) return "请填写密码或私钥路径";
    return {
      password: pwd || null,
      identityFile: key || null,
      passphrase: key && passphrase ? passphrase : null,
    };
  }

  async function testConnection() {
    setTestError(null);
    setTestResult(null);
    const cred = credentialPayload();
    if (typeof cred === "string") {
      setTestError(cred);
      return;
    }
    setTesting(true);
    try {
      const fingerprint = await testHostDraft({
        existingId: isEdit && host ? host.id : null,
        address,
        port: Number(port),
        username,
        password: cred.password,
        identityFile: cred.identityFile,
        passphrase: cred.passphrase,
      });
      setTestResult(fingerprint);
    } catch (err) {
      setTestError(toErrorMessage(err));
    } finally {
      setTesting(false);
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    const cred = credentialPayload();
    if (typeof cred === "string") {
      setError(cred);
      return;
    }
    setBusy(true);
    try {
      let saved: Host;
      if (isEdit && host) {
        saved = await updateHost({
          hostRef: host.id,
          name,
          address,
          port: Number(port),
          username,
          password: cred.password,
          identityFile: cred.identityFile,
          passphrase: cred.passphrase,
          tags: parseTags(tags),
        });
      } else {
        saved = await addHost({
          name,
          address,
          port: Number(port),
          username,
          password: cred.password,
          identityFile: cred.identityFile,
          passphrase: cred.passphrase,
          tags: parseTags(tags),
        });
      }
      await onSaved(saved);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const input =
    "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-sm outline-none focus:border-sky-500";
  const passwordPlaceholder = isEdit
    ? currentAuthType === "password"
      ? "当前为密码认证；留空保持不变，输入则更换密码"
      : currentAuthType === "none"
        ? "输入密码以启用 SSH 密码认证（留空保持未配置）"
        : "输入密码可切换为密码认证（留空保持私钥认证）"
    : "密码（加密存储）";
  const keyPlaceholder = isEdit
    ? "私钥路径"
    : "或私钥路径（二选一）";

  return (
    <form id={formId} onSubmit={submit} className="space-y-2 text-sm">
      {isEdit && host?.managed_by === "cloud" && (
        <div className="rounded border border-amber-800/60 bg-amber-950/30 px-2 py-1 text-[11px] text-amber-200">
          该主机由云同步自动创建，不可删除；填写 SSH 凭据后即可连接。
        </div>
      )}
      <input
        className={input}
        placeholder="名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <div className="flex gap-2">
        <input
          className={input}
          placeholder="地址 IP / 域名"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          required
        />
        <input
          className={`${input} w-20`}
          placeholder="端口"
          value={port}
          onChange={(e) => setPort(e.target.value)}
          required
        />
      </div>
      <input
        className={input}
        placeholder="用户名"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
        required
      />
      {isEdit && currentAuthType && (
        <div className="text-[11px] text-slate-500">
          当前认证：
          {currentAuthType === "password"
            ? "密码"
            : currentAuthType === "private_key"
              ? "私钥"
              : "未配置（云同步自动创建）"}
        </div>
      )}
      <input
        className={input}
        type="password"
        placeholder={passwordPlaceholder}
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      <input
        className={input}
        placeholder={keyPlaceholder}
        value={identityFile}
        onChange={(e) => setIdentityFile(e.target.value)}
      />
      <input
        className={input}
        type="password"
        placeholder="私钥口令（可选；编辑时留空保持不变）"
        value={passphrase}
        onChange={(e) => setPassphrase(e.target.value)}
      />
      <input
        className={input}
        placeholder="标签，逗号分隔（如 prod,web）"
        value={tags}
        onChange={(e) => setTags(e.target.value)}
      />
      {testError && (
        <div className="rounded border border-rose-800 bg-rose-950/40 px-2 py-1 text-xs text-rose-300 break-all whitespace-pre-wrap">
          连接失败：{testError}
        </div>
      )}
      {testResult && (
        <div className="rounded border border-emerald-800 bg-emerald-950/40 px-2 py-1 text-xs text-emerald-300 break-all">
          连接成功 · 主机指纹：{testResult}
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

export function HostBatchForm({
  hosts,
  onSaved,
  onCancel,
}: {
  hosts: Host[];
  onSaved: (hosts: Host[]) => void | Promise<void>;
  onCancel: () => void;
}) {
  const first = hosts[0];
  const samePort = hosts.every((h) => h.port === first.port);
  const sameUsername = hosts.every((h) => h.username === first.username);
  const firstKeyPath =
    first.auth?.type === "private_key" ? first.auth.path ?? "" : null;
  const sameKeyPath =
    firstKeyPath !== null &&
    hosts.every((h) => h.auth?.type === "private_key" && (h.auth.path ?? "") === firstKeyPath);
  const sameTags = hosts.every(
    (h) =>
      h.tags.length === first.tags.length &&
      h.tags.every((tag, index) => tag === first.tags[index]),
  );

  const initialTags = sameTags ? first.tags.join(", ") : "";
  const [port, setPort] = useState(samePort ? String(first.port) : "");
  const [username, setUsername] = useState(sameUsername ? first.username : "");
  const [password, setPassword] = useState("");
  const [identityFile, setIdentityFile] = useState(sameKeyPath ? firstKeyPath ?? "" : "");
  const [passphrase, setPassphrase] = useState("");
  const [tags, setTags] = useState(initialTags);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    const pwd = password.trim();
    const key = identityFile.trim();
    let keyApply = key || null;
    if (pwd && key) {
      if (sameKeyPath && key === (firstKeyPath ?? "")) {
        // Entering a password overrides the prefilled shared key path.
        keyApply = null;
      } else {
        setError("密码与私钥路径二选一");
        return;
      }
    }
    let parsedPort: number | null = null;
    if (port.trim()) {
      const value = Number(port.trim());
      if (!Number.isInteger(value) || value < 1 || value > 65535) {
        setError("端口需为 1-65535 的整数");
        return;
      }
      parsedPort = value;
    }
    const nextUsername = username.trim();
    const tagsDirty = tags !== initialTags;
    const nextTags = tagsDirty ? parseTags(tags) : null;

    setBusy(true);
    try {
      const updated: Host[] = [];
      for (const host of hosts) {
        const saved = await updateHost({
          hostRef: host.id,
          name: host.name,
          address: host.address,
          port: parsedPort ?? host.port,
          username: nextUsername || host.username,
          password: pwd || null,
          identityFile: keyApply,
          passphrase: passphrase || null,
          tags: nextTags ?? host.tags,
        });
        updated.push(saved);
      }
      await onSaved(updated);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const input =
    "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-sm outline-none focus:border-sky-500";

  return (
    <form onSubmit={submit} className="space-y-2 text-sm">
      <div className="rounded border border-sky-900/60 bg-sky-950/30 px-2 py-1 text-[11px] text-sky-200">
        将应用到选中的 {hosts.length} 台主机，名称与地址 IP 保持不变；值不一致的字段留空，填写后统一更新。
      </div>
      <div className="max-h-20 overflow-y-auto rounded border border-ink-700 bg-ink-950 px-2 py-1 text-[11px] text-slate-400">
        {hosts.map((h) => h.name).join("、")}
      </div>
      <div className="grid grid-cols-[6rem_1fr] gap-2">
        <input
          className={input}
          placeholder={
            samePort ? "端口" : `端口（原值不一致，留空保持不变）`
          }
          value={port}
          onChange={(e) => setPort(e.target.value)}
        />
        <input
          className={input}
          placeholder={
            sameUsername ? "用户名" : `用户名（原值不一致，留空保持不变）`
          }
          value={username}
          onChange={(e) => setUsername(e.target.value)}
        />
      </div>
      <input
        className={input}
        type="password"
        placeholder="密码（留空保持不变；输入则全部切换为密码认证）"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      <input
        className={input}
        placeholder={
          sameKeyPath
            ? "私钥路径"
            : "私钥路径（留空保持不变；输入则全部切换为私钥认证）"
        }
        value={identityFile}
        onChange={(e) => setIdentityFile(e.target.value)}
      />
      <input
        className={input}
        type="password"
        placeholder="私钥口令（留空保持不变；输入则更新私钥口令）"
        value={passphrase}
        onChange={(e) => setPassphrase(e.target.value)}
      />
      <input
        className={input}
        placeholder={
          sameTags
            ? "标签，逗号分隔（如 prod,web）"
            : "标签（原值不一致，留空保持不变）"
        }
        value={tags}
        onChange={(e) => setTags(e.target.value)}
      />
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
      <div className="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onClick={onCancel}
          className="rounded border border-ink-600 px-3 py-1 text-slate-300 hover:bg-ink-800"
        >
          取消
        </button>
        <button
          type="submit"
          disabled={busy}
          className="rounded bg-sky-600 px-3 py-1 text-white hover:bg-sky-500 disabled:opacity-50"
        >
          {busy ? "保存中…" : `保存到 ${hosts.length} 台主机`}
        </button>
      </div>
    </form>
  );
}

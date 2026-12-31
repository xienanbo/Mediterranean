import { useEffect, useState } from "react";
import { toErrorMessage } from "../api/errors";
import { addJenkinsServer, updateJenkinsServer } from "../api/release";
import type { JenkinsServerInfo } from "../api/types";
import { formInputCls } from "../lib/ui";

export function JenkinsServerForm({
  mode = "add",
  server,
  formId,
  onSaved,
  onActionState,
}: {
  mode?: "add" | "edit";
  server?: JenkinsServerInfo;
  formId: string;
  onSaved: (server: JenkinsServerInfo) => void | Promise<void>;
  onActionState: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const [name, setName] = useState(server?.name ?? "default");
  const [url, setUrl] = useState(server?.url ?? "");
  const [username, setUsername] = useState(server?.username ?? "");
  const [token, setToken] = useState("");
  const [verifyTls, setVerifyTls] = useState(server?.verify_tls ?? true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    onActionState({ busy, testing: false });
  }, [busy, onActionState]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      let saved: JenkinsServerInfo;
      if (isEdit && server) {
        saved = await updateJenkinsServer({
          serverRef: server.id,
          name: name.trim() || "default",
          url: url.trim(),
          username: username.trim(),
          token: token.trim() || null,
          verifyTls,
        });
      } else {
        saved = await addJenkinsServer({
          name: name.trim() || "default",
          url: url.trim(),
          username: username.trim(),
          token,
          verifyTls,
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
        placeholder="名称（默认 default）"
        value={name}
        onChange={(e) => setName(e.target.value)}
      />
      <input
        className={formInputCls}
        placeholder="https://jenkins.example.com"
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        placeholder="用户名"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        type="password"
        placeholder={isEdit ? "API Token（留空保持不变）" : "API Token（加密存储）"}
        value={token}
        onChange={(e) => setToken(e.target.value)}
        required={!isEdit}
      />
      <label className="flex items-center gap-2 text-xs text-slate-400">
        <input
          type="checkbox"
          checked={verifyTls}
          onChange={(e) => setVerifyTls(e.target.checked)}
        />
        校验 TLS 证书（自签证书可取消）
      </label>
      <div className="text-[10px] text-slate-500">
        令牌仅保存在本地加密库，不会回显，也不暴露给 AI / CLI 调用方。
      </div>
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
    </form>
  );
}

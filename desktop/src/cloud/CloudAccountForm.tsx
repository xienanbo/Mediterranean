import { useEffect, useState } from "react";
import {
  addCloudAccount,
  testCloudAccountDraft,
  updateCloudAccount,
} from "../api/cloud";
import { toErrorMessage } from "../api/errors";
import { parseRegions } from "../lib/format";
import { formInputCls } from "../lib/ui";
import type { CloudAccount } from "./model";

export function CloudAccountForm({
  mode,
  account,
  initialProvider,
  onSaved,
  onCancel,
  embedded = false,
  formId,
  testNonce = 0,
  onActionState,
}: {
  mode: "add" | "edit";
  account?: CloudAccount;
  initialProvider?: "aliyun" | "huawei" | "tencent";
  onSaved: (account: CloudAccount) => void | Promise<void>;
  onCancel: () => void;
  embedded?: boolean;
  formId?: string;
  testNonce?: number;
  onActionState?: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const [name, setName] = useState(account?.name ?? "");
  const [provider, setProvider] = useState(account?.provider ?? initialProvider ?? "aliyun");
  const [accessKeyId, setAccessKeyId] = useState(account?.access_key_id ?? "");
  const [secretAccessKey, setSecretAccessKey] = useState("");
  const [regions, setRegions] = useState(account?.regions.join(", ") ?? "");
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
    if (!accessKeyId.trim()) {
      setTestError("请填写 AccessKey ID / SecretId");
      return;
    }
    if (!isEdit && !secretAccessKey.trim()) {
      setTestError("请填写 Secret");
      return;
    }
    setTesting(true);
    try {
      const message = await testCloudAccountDraft({
        existingId: isEdit && account ? account.id : null,
        provider,
        accessKeyId,
        secretAccessKey: secretAccessKey.trim() ? secretAccessKey : null,
        regions: parseRegions(regions),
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
    if (!isEdit && !secretAccessKey.trim()) {
      setError("请填写 Secret");
      return;
    }
    setBusy(true);
    try {
      let saved: CloudAccount;
      if (isEdit && account) {
        saved = await updateCloudAccount({
          accountRef: account.id,
          name,
          provider,
          accessKeyId,
          secretAccessKey: secretAccessKey.trim() ? secretAccessKey : null,
          regions: parseRegions(regions),
        });
      } else {
        saved = await addCloudAccount({
          name,
          provider,
          accessKeyId,
          secretAccessKey,
          regions: parseRegions(regions),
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
        placeholder="账号名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <select
        className={formInputCls}
        value={provider}
        onChange={(e) => setProvider(e.target.value)}
      >
        <option value="aliyun">阿里云 (aliyun)</option>
        <option value="huawei">华为云 (huawei)</option>
        <option value="tencent">腾讯云 (tencent)</option>
      </select>
      <input
        className={formInputCls}
        placeholder="AccessKey ID / SecretId"
        value={accessKeyId}
        onChange={(e) => setAccessKeyId(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        type="password"
        placeholder={
          isEdit
            ? "Secret（留空保持不变，输入则更换密钥）"
            : "AccessKey Secret / SecretKey（加密存储）"
        }
        value={secretAccessKey}
        onChange={(e) => setSecretAccessKey(e.target.value)}
      />
      <input
        className={formInputCls}
        placeholder="地域，逗号分隔（可空：华为默认4个/腾讯默认5个/阿里自动发现）"
        value={regions}
        onChange={(e) => setRegions(e.target.value)}
      />
      <div className="text-[10px] text-slate-500">
        密钥仅写入本地加密凭据库，列表中只显示 AK ID。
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

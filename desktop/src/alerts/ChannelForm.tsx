import { useEffect, useState } from "react";
import { addNotificationChannel } from "../api/alerts";
import { toErrorMessage } from "../api/errors";
import { formInputCls } from "../lib/ui";

export function ChannelForm({
  initialKind,
  formId,
  onSaved,
  onActionState,
}: {
  initialKind: "webhook" | "feishu";
  formId: string;
  onSaved: () => void | Promise<void>;
  onActionState: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [secret, setSecret] = useState("");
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
      await addNotificationChannel({
        name: name.trim(),
        kind: initialKind,
        url: url.trim(),
        secret: secret || null,
      });
      await onSaved();
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  const isFeishu = initialKind === "feishu";
  return (
    <form id={formId} onSubmit={submit} className="space-y-2 text-sm">
      <input
        className={formInputCls}
        placeholder="渠道名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <div className="text-[11px] text-slate-500">
        类型：{isFeishu ? "飞书机器人" : "通用 Webhook"}
      </div>
      <input
        className={formInputCls}
        placeholder={
          isFeishu ? "飞书自定义机器人 Webhook 地址" : "目标 URL，如 https://example.com/hook"
        }
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        type="password"
        placeholder={
          isFeishu
            ? "签名校验密钥（可选，加密存储）"
            : "签名密钥（可选，用于 X-Mediterranean-Signature，加密存储）"
        }
        value={secret}
        onChange={(e) => setSecret(e.target.value)}
      />
      <div className="text-[10px] text-slate-500">
        {isFeishu
          ? "按飞书官方自定义机器人签名算法发送文本消息。"
          : "Webhook 请求体为 JSON，带密钥时附加 HMAC-SHA256 签名头。"}
      </div>
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
    </form>
  );
}

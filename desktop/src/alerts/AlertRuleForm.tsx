import { useEffect, useState } from "react";
import { addAlertRule, listNotificationChannels } from "../api/alerts";
import { toErrorMessage } from "../api/errors";
import { formInputCls, inputCls } from "../lib/ui";

const EVENT_TYPES = [
  { value: "policy_denied", label: "策略拦截" },
  { value: "host_key_error", label: "主机密钥异常" },
  { value: "host_connection_failed", label: "主机连接失败" },
  { value: "cloud_instances_changed", label: "云实例变更" },
  { value: "registry_health_changed", label: "注册中心健康变化" },
  { value: "test", label: "测试" },
];

interface ChannelOption {
  id: string;
  name: string;
}

export function AlertRuleForm({
  formId,
  onSaved,
  onActionState,
}: {
  formId: string;
  onSaved: () => void | Promise<void>;
  onActionState: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const [name, setName] = useState("");
  const [events, setEvents] = useState<string[]>(["policy_denied", "host_key_error"]);
  const [channelIds, setChannelIds] = useState<string[]>([]);
  const [channels, setChannels] = useState<ChannelOption[]>([]);
  const [cooldown, setCooldown] = useState("300");
  const [enabled, setEnabled] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void listNotificationChannels()
      .then((list) => setChannels(list.map((item) => ({ id: item.id, name: item.name }))))
      .catch((err) => setError(toErrorMessage(err)));
  }, []);

  useEffect(() => {
    onActionState({ busy, testing: false });
  }, [busy, onActionState]);

  function toggle(list: string[], value: string): string[] {
    return list.includes(value) ? list.filter((item) => item !== value) : [...list, value];
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    const seconds = Number(cooldown);
    if (!Number.isInteger(seconds) || seconds < 0 || seconds > 604800) {
      setError("冷却时间需为 0-604800 的整数秒");
      return;
    }
    setError(null);
    setBusy(true);
    try {
      await addAlertRule({
        name: name.trim(),
        eventTypes: events,
        channelIds,
        cooldownSeconds: seconds,
        enabled,
      });
      await onSaved();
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
        placeholder="规则名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <div>
        <div className="mb-1 text-[11px] text-slate-400">
          事件类型（全不选 = 匹配全部事件）
        </div>
        <div className="flex flex-wrap gap-1.5">
          {EVENT_TYPES.map((item) => (
            <label
              key={item.value}
              className="flex cursor-pointer items-center gap-1 rounded border border-ink-700 px-2 py-1 text-[11px] text-slate-300"
            >
              <input
                type="checkbox"
                checked={events.includes(item.value)}
                onChange={() => setEvents((prev) => toggle(prev, item.value))}
              />
              {item.label}
            </label>
          ))}
        </div>
      </div>
      <div>
        <div className="mb-1 text-[11px] text-slate-400">
          通知渠道（全不选 = 所有渠道）
        </div>
        <div className="flex flex-wrap gap-1.5">
          {channels.length === 0 && (
            <span className="text-[11px] text-slate-600">暂无通知渠道，可先添加渠道</span>
          )}
          {channels.map((channel) => (
            <label
              key={channel.id}
              className="flex cursor-pointer items-center gap-1 rounded border border-ink-700 px-2 py-1 text-[11px] text-slate-300"
            >
              <input
                type="checkbox"
                checked={channelIds.includes(channel.id)}
                onChange={() => setChannelIds((prev) => toggle(prev, channel.id))}
              />
              {channel.name}
            </label>
          ))}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2 text-[11px] text-slate-400">
          冷却时间（秒）
          <input
            className={`${inputCls} w-24`}
            value={cooldown}
            onChange={(e) => setCooldown(e.target.value)}
          />
        </label>
        <label className="flex items-center gap-1 text-[11px] text-slate-300">
          <input
            type="checkbox"
            checked={enabled}
            onChange={(e) => setEnabled(e.target.checked)}
          />
          启用
        </label>
      </div>
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
    </form>
  );
}

import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useMessageNotifier } from "./MessageCenter";
import { formatTime } from "./lib/format";
import { btnCls, btnGhostCls, inputCls } from "./lib/ui";

interface NotificationChannel {
  id: string;
  name: string;
  kind: string;
  url: string;
  has_secret: boolean;
  created_at: string;
  updated_at: string;
}

interface AlertRule {
  id: string;
  name: string;
  event_types: string[];
  channel_ids: string[];
  cooldown_seconds: number;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

interface AlertDelivery {
  channel_id: string;
  channel_name: string;
  kind: string;
  ok: boolean;
  error: string | null;
}

interface AlertRecord {
  id: string;
  rule_id: string | null;
  rule_name: string | null;
  event_type: string;
  severity: string;
  title: string;
  message: string;
  dedup_key: string;
  deliveries: AlertDelivery[];
  created_at: string;
}

interface AlertTriggerResult {
  event_type: string;
  matched_rules: number;
  suppressed: number;
  alerts: AlertRecord[];
}

const EVENT_TYPES = [
  { value: "policy_denied", label: "策略拦截" },
  { value: "host_key_error", label: "主机密钥异常" },
  { value: "host_connection_failed", label: "主机连接失败" },
  { value: "cloud_instances_changed", label: "云实例变更" },
  { value: "registry_health_changed", label: "注册中心健康变化" },
  { value: "test", label: "测试" },
];

const KIND_NAMES: Record<string, string> = {
  webhook: "通用 Webhook",
  feishu: "飞书机器人",
};

const SEVERITY_STYLES: Record<string, string> = {
  critical: "bg-rose-900/60 text-rose-300",
  warning: "bg-amber-900/60 text-amber-300",
  info: "bg-sky-900/60 text-sky-300",
};

export default function AlertsView() {
  const [channels, setChannels] = useState<NotificationChannel[]>([]);
  const [rules, setRules] = useState<AlertRule[]>([]);
  const [alerts, setAlerts] = useState<AlertRecord[]>([]);
  const notify = useMessageNotifier();
  const reportError = (title: string, err: unknown) => {
    const text = String(err);
    notify({
      level: "error",
      title,
      summary: text.slice(0, 90),
      content: text,
      page: "预警",
      pageId: "alerts",
    });
  };
  const [busy, setBusy] = useState(false);

  const [showChannelForm, setShowChannelForm] = useState(false);
  const [chName, setChName] = useState("");
  const [chKind, setChKind] = useState("webhook");
  const [chUrl, setChUrl] = useState("");
  const [chSecret, setChSecret] = useState("");

  const [showRuleForm, setShowRuleForm] = useState(false);
  const [ruleName, setRuleName] = useState("");
  const [ruleEvents, setRuleEvents] = useState<string[]>(["policy_denied", "host_key_error"]);
  const [ruleChannels, setRuleChannels] = useState<string[]>([]);
  const [ruleCooldown, setRuleCooldown] = useState("300");
  const [ruleEnabled, setRuleEnabled] = useState(true);

  const [testMessage, setTestMessage] = useState("");

  const loadAll = useCallback(async () => {
    const [ch, ru, al] = await Promise.all([
      invoke<NotificationChannel[]>("list_notification_channels"),
      invoke<AlertRule[]>("list_alert_rules"),
      invoke<AlertRecord[]>("list_alerts", { limit: 100 }),
    ]);
    setChannels(ch);
    setRules(ru);
    setAlerts(al);
  }, []);

  useEffect(() => {
    loadAll().catch((err) => reportError("加载预警数据失败", err));
  }, [loadAll]);

  async function submitChannel(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      const channel = await invoke<NotificationChannel>("add_notification_channel", {
        name: chName,
        kind: chKind,
        url: chUrl,
        secret: chSecret || null,
      });
      setShowChannelForm(false);
      setChName("");
      setChUrl("");
      setChSecret("");
      notify({
        level: "success",
        title: "通知渠道已添加",
        summary: `「${channel.name}」（${KIND_NAMES[channel.kind] ?? channel.kind}）`,
        page: "预警",
        pageId: "alerts",
      });
      await loadAll();
    } catch (err) {
      reportError("添加通知渠道失败", err);
    } finally {
      setBusy(false);
    }
  }

  async function removeChannel(channel: NotificationChannel) {
    if (!confirm(`确定删除通知渠道「${channel.name}」？其签名密钥也会被删除。`)) return;
    setBusy(true);
    try {
      await invoke("remove_notification_channel", { channelRef: channel.id });
      await loadAll();
      notify({
        level: "success",
        title: "通知渠道已删除",
        summary: `已移除「${channel.name}」`,
        page: "预警",
        pageId: "alerts",
      });
    } catch (err) {
      reportError("删除通知渠道失败", err);
    } finally {
      setBusy(false);
    }
  }

  async function testChannel(channel: NotificationChannel) {
    setBusy(true);
    try {
      const record = await invoke<AlertRecord>("test_notification_channel", {
        channelRef: channel.id,
        message: testMessage.trim() || null,
      });
      const delivery = record.deliveries[0];
      if (delivery?.ok) {
        notify({
          level: "success",
          title: "测试消息已发送",
          summary: `通道「${channel.name}」测试消息已发送`,
          page: "预警",
          pageId: "alerts",
        });
      } else {
        const text = `通道「${channel.name}」测试失败：${delivery?.error ?? "未知错误"}`;
        notify({
          level: "error",
          title: "通道测试失败",
          summary: text.slice(0, 90),
          content: text,
          page: "预警",
          pageId: "alerts",
        });
      }
      await loadAll();
    } catch (err) {
      reportError("测试通知渠道失败", err);
    } finally {
      setBusy(false);
    }
  }

  function toggleEvent(value: string) {
    setRuleEvents((prev) =>
      prev.includes(value) ? prev.filter((v) => v !== value) : [...prev, value],
    );
  }

  function toggleChannel(id: string) {
    setRuleChannels((prev) =>
      prev.includes(id) ? prev.filter((v) => v !== id) : [...prev, id],
    );
  }

  async function submitRule(e: React.FormEvent) {
    e.preventDefault();
    const cooldown = Number(ruleCooldown);
    if (!Number.isInteger(cooldown) || cooldown < 0 || cooldown > 604800) {
      notify({
        level: "warning",
        title: "冷却时间不合法",
        summary: "冷却时间需为 0-604800 的整数秒",
        page: "预警",
        pageId: "alerts",
        key: "alerts-rule-cooldown-invalid",
      });
      return;
    }
    setBusy(true);
    try {
      const rule = await invoke<AlertRule>("add_alert_rule", {
        name: ruleName,
        eventTypes: ruleEvents,
        channelIds: ruleChannels,
        cooldownSeconds: cooldown,
        enabled: ruleEnabled,
      });
      setShowRuleForm(false);
      setRuleName("");
      notify({
        level: "success",
        title: "预警规则已添加",
        summary: `「${rule.name}」`,
        page: "预警",
        pageId: "alerts",
      });
      await loadAll();
    } catch (err) {
      reportError("添加预警规则失败", err);
    } finally {
      setBusy(false);
    }
  }

  async function removeRule(rule: AlertRule) {
    if (!confirm(`确定删除预警规则「${rule.name}」？`)) return;
    setBusy(true);
    try {
      await invoke("remove_alert_rule", { ruleRef: rule.id });
      await loadAll();
      notify({
        level: "success",
        title: "预警规则已删除",
        summary: `已移除「${rule.name}」`,
        page: "预警",
        pageId: "alerts",
      });
    } catch (err) {
      reportError("删除预警规则失败", err);
    } finally {
      setBusy(false);
    }
  }

  async function sendTestThroughRules() {
    setBusy(true);
    try {
      const result = await invoke<AlertTriggerResult>("send_test_alert", {
        message: testMessage.trim() || null,
      });
      const lines = [
        `测试事件：命中规则 ${result.matched_rules} 条，冷却抑制 ${result.suppressed} 条，生成预警 ${result.alerts.length} 条`,
      ];
      for (const alert of result.alerts) {
        for (const delivery of alert.deliveries) {
          lines.push(
            `${delivery.channel_name} [${delivery.kind}] ${delivery.ok ? "发送成功" : `失败：${delivery.error ?? ""}`}`,
          );
        }
      }
      notify({
        key: "alerts-test-through-rules",
        level: result.alerts.length > 0 ? "success" : "info",
        title: "测试事件已触发",
        summary: lines[0],
        content: lines.join("\n"),
        page: "预警",
        pageId: "alerts",
      });
      await loadAll();
    } catch (err) {
      reportError("发送测试预警失败", err);
    } finally {
      setBusy(false);
    }
  }

  const channelName = (id: string) =>
    channels.find((c) => c.id === id)?.name ?? id.slice(0, 8);

  return (
    <main className="min-h-0 flex-1 overflow-y-auto p-4 text-xs">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="text-base font-medium text-slate-200">预警中心</div>
          <div className="mt-0.5 text-slate-500">
            通知渠道 · 规则匹配与冷却去重 · 预警历史
          </div>
        </div>
        <button
          onClick={() => loadAll().catch((e) => reportError("加载预警数据失败", e))}
          className={btnGhostCls}
        >
          刷新
        </button>
      </div>

      <section className="mb-5 rounded border border-ink-700 bg-ink-900 p-3">
        <div className="mb-2 flex items-center justify-between">
          <span className="font-medium text-slate-300">
            通知渠道（{channels.length}）
          </span>
          <button onClick={() => setShowChannelForm((v) => !v)} className={btnCls}>
            {showChannelForm ? "收起" : "+ 添加渠道"}
          </button>
        </div>
        {showChannelForm && (
          <form onSubmit={submitChannel} className="mb-3 space-y-2 rounded border border-ink-700 bg-ink-950 p-3">
            <div className="grid grid-cols-2 gap-2">
              <input
                className={inputCls}
                placeholder="渠道名称（唯一）"
                value={chName}
                onChange={(e) => setChName(e.target.value)}
                required
              />
              <select
                className={inputCls}
                value={chKind}
                onChange={(e) => setChKind(e.target.value)}
              >
                <option value="webhook">通用 Webhook</option>
                <option value="feishu">飞书机器人</option>
              </select>
            </div>
            <input
              className={inputCls}
              placeholder={
                chKind === "feishu"
                  ? "飞书自定义机器人 Webhook 地址"
                  : "目标 URL，如 https://example.com/hook"
              }
              value={chUrl}
              onChange={(e) => setChUrl(e.target.value)}
              required
            />
            <input
              className={inputCls}
              type="password"
              placeholder={
                chKind === "feishu"
                  ? "签名校验密钥（可选，加密存储）"
                  : "签名密钥（可选，用于 X-Mediterranean-Signature，加密存储）"
              }
              value={chSecret}
              onChange={(e) => setChSecret(e.target.value)}
            />
            <div className="text-[10px] text-slate-500">
              Webhook 请求体为 JSON，带密钥时附加 HMAC-SHA256 签名头；飞书机器人按官方自定义机器人签名算法。
            </div>
            <div className="flex justify-end gap-2">
              <button type="button" onClick={() => setShowChannelForm(false)} className={btnGhostCls}>
                取消
              </button>
              <button type="submit" disabled={busy} className={btnCls}>
                {busy ? "保存中…" : "保存"}
              </button>
            </div>
          </form>
        )}
        <table className="w-full text-[11px]">
          <thead className="text-slate-500">
            <tr>
              <th className="px-2 py-1.5 text-left font-normal">名称</th>
              <th className="px-2 py-1.5 text-left font-normal">类型</th>
              <th className="px-2 py-1.5 text-left font-normal">地址</th>
              <th className="px-2 py-1.5 text-left font-normal">签名密钥</th>
              <th className="px-2 py-1.5 text-right font-normal">操作</th>
            </tr>
          </thead>
          <tbody>
            {channels.length === 0 && (
              <tr>
                <td colSpan={5} className="px-2 py-4 text-center text-slate-500">
                  还没有通知渠道，先添加 Webhook 或飞书机器人。
                </td>
              </tr>
            )}
            {channels.map((channel) => (
              <tr key={channel.id} className="border-t border-ink-800">
                <td className="px-2 py-1.5 text-slate-200">{channel.name}</td>
                <td className="px-2 py-1.5 text-slate-400">
                  {KIND_NAMES[channel.kind] ?? channel.kind}
                </td>
                <td className="max-w-[320px] truncate px-2 py-1.5 font-mono text-slate-400" title={channel.url}>
                  {channel.url}
                </td>
                <td className="px-2 py-1.5 text-slate-400">{channel.has_secret ? "已配置" : "无"}</td>
                <td className="px-2 py-1.5 text-right">
                  <button
                    onClick={() => testChannel(channel)}
                    disabled={busy}
                    className="mr-3 text-sky-300 hover:text-sky-200 disabled:opacity-40"
                  >
                    测试
                  </button>
                  <button
                    onClick={() => removeChannel(channel)}
                    disabled={busy}
                    className="text-rose-400 hover:text-rose-300 disabled:opacity-40"
                  >
                    删除
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>

      <section className="mb-5 rounded border border-ink-700 bg-ink-900 p-3">
        <div className="mb-2 flex items-center justify-between">
          <span className="font-medium text-slate-300">预警规则（{rules.length}）</span>
          <button onClick={() => setShowRuleForm((v) => !v)} className={btnCls}>
            {showRuleForm ? "收起" : "+ 添加规则"}
          </button>
        </div>
        {showRuleForm && (
          <form onSubmit={submitRule} className="mb-3 space-y-2 rounded border border-ink-700 bg-ink-950 p-3">
            <input
              className={inputCls}
              placeholder="规则名称（唯一）"
              value={ruleName}
              onChange={(e) => setRuleName(e.target.value)}
              required
            />
            <div>
              <div className="mb-1 text-[11px] text-slate-400">事件类型（全不选 = 匹配全部事件）</div>
              <div className="flex flex-wrap gap-2">
                {EVENT_TYPES.map((item) => (
                  <label
                    key={item.value}
                    className="flex cursor-pointer items-center gap-1 rounded border border-ink-700 px-2 py-1 text-[11px] text-slate-300"
                  >
                    <input
                      type="checkbox"
                      checked={ruleEvents.includes(item.value)}
                      onChange={() => toggleEvent(item.value)}
                    />
                    {item.label}
                    <span className="font-mono text-[10px] text-slate-600">{item.value}</span>
                  </label>
                ))}
              </div>
            </div>
            <div>
              <div className="mb-1 text-[11px] text-slate-400">
                通知渠道（全不选 = 所有渠道）
              </div>
              <div className="flex flex-wrap gap-2">
                {channels.length === 0 && (
                  <span className="text-[11px] text-slate-600">暂无渠道，可先添加渠道</span>
                )}
                {channels.map((channel) => (
                  <label
                    key={channel.id}
                    className="flex cursor-pointer items-center gap-1 rounded border border-ink-700 px-2 py-1 text-[11px] text-slate-300"
                  >
                    <input
                      type="checkbox"
                      checked={ruleChannels.includes(channel.id)}
                      onChange={() => toggleChannel(channel.id)}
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
                  value={ruleCooldown}
                  onChange={(e) => setRuleCooldown(e.target.value)}
                />
              </label>
              <label className="flex items-center gap-1 text-[11px] text-slate-300">
                <input
                  type="checkbox"
                  checked={ruleEnabled}
                  onChange={(e) => setRuleEnabled(e.target.checked)}
                />
                启用
              </label>
            </div>
            <div className="flex justify-end gap-2">
              <button type="button" onClick={() => setShowRuleForm(false)} className={btnGhostCls}>
                取消
              </button>
              <button type="submit" disabled={busy} className={btnCls}>
                {busy ? "保存中…" : "保存"}
              </button>
            </div>
          </form>
        )}
        <table className="w-full text-[11px]">
          <thead className="text-slate-500">
            <tr>
              <th className="px-2 py-1.5 text-left font-normal">名称</th>
              <th className="px-2 py-1.5 text-left font-normal">事件类型</th>
              <th className="px-2 py-1.5 text-left font-normal">通知渠道</th>
              <th className="px-2 py-1.5 text-right font-normal">冷却</th>
              <th className="px-2 py-1.5 text-left font-normal">状态</th>
              <th className="px-2 py-1.5 text-right font-normal">操作</th>
            </tr>
          </thead>
          <tbody>
            {rules.length === 0 && (
              <tr>
                <td colSpan={6} className="px-2 py-4 text-center text-slate-500">
                  还没有预警规则。
                </td>
              </tr>
            )}
            {rules.map((rule) => (
              <tr key={rule.id} className="border-t border-ink-800">
                <td className="px-2 py-1.5 text-slate-200">{rule.name}</td>
                <td className="px-2 py-1.5 font-mono text-[10px] text-slate-400">
                  {rule.event_types.length === 0 ? "*" : rule.event_types.join(", ")}
                </td>
                <td className="px-2 py-1.5 text-slate-400">
                  {rule.channel_ids.length === 0
                    ? "全部"
                    : rule.channel_ids.map(channelName).join(", ")}
                </td>
                <td className="px-2 py-1.5 text-right text-slate-400">{rule.cooldown_seconds}s</td>
                <td className="px-2 py-1.5">
                  <span className={rule.enabled ? "text-emerald-300" : "text-slate-600"}>
                    {rule.enabled ? "启用" : "停用"}
                  </span>
                </td>
                <td className="px-2 py-1.5 text-right">
                  <button
                    onClick={() => removeRule(rule)}
                    disabled={busy}
                    className="text-rose-400 hover:text-rose-300 disabled:opacity-40"
                  >
                    删除
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>

      <section className="rounded border border-ink-700 bg-ink-900 p-3">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <span className="font-medium text-slate-300">
            预警历史（最近 {alerts.length} 条）
          </span>
          <div className="flex flex-wrap items-center gap-2">
            <input
              className={`${inputCls} w-64`}
              placeholder="测试消息内容（可选）"
              value={testMessage}
              onChange={(e) => setTestMessage(e.target.value)}
            />
            <button onClick={sendTestThroughRules} disabled={busy} className={btnCls}>
              {busy ? "发送中…" : "发送测试预警"}
            </button>
          </div>
        </div>
        {alerts.length === 0 && (
          <div className="py-4 text-center text-slate-500">
            暂无预警记录。可点击「发送测试预警」验证规则与渠道。
          </div>
        )}
        <ul className="space-y-2">
          {alerts.map((alert) => (
            <li key={alert.id} className="rounded border border-ink-700 bg-ink-950 p-2">
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className={`rounded px-1.5 py-0.5 text-[10px] ${
                    SEVERITY_STYLES[alert.severity] ?? "bg-ink-800 text-slate-300"
                  }`}
                >
                  {alert.severity}
                </span>
                <span className="font-mono text-[10px] text-slate-500">
                  {alert.event_type}
                </span>
                {alert.rule_name && (
                  <span className="rounded bg-ink-800 px-1.5 py-0.5 text-[10px] text-slate-400">
                    规则：{alert.rule_name}
                  </span>
                )}
                <span className="ml-auto text-[10px] text-slate-500">
                  {formatTime(alert.created_at)}
                </span>
              </div>
              <div className="mt-1 text-slate-200">{alert.title}</div>
              <div className="mt-0.5 break-all whitespace-pre-wrap text-slate-400">
                {alert.message}
              </div>
              {alert.deliveries.length > 0 && (
                <div className="mt-1 flex flex-wrap gap-1.5">
                  {alert.deliveries.map((delivery) => (
                    <span
                      key={delivery.channel_id}
                      className={`rounded px-1.5 py-0.5 text-[10px] ${
                        delivery.ok
                          ? "bg-emerald-900/40 text-emerald-300"
                          : "bg-rose-900/50 text-rose-300"
                      }`}
                      title={delivery.error ?? ""}
                    >
                      {delivery.channel_name} · {delivery.ok ? "成功" : "失败"}
                    </span>
                  ))}
                </div>
              )}
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}

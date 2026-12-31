import { currentPeriod } from "../model";
import type { CloudDailyCost, CloudMonthlyCost, CloudRenewalItem } from "../model";

export { cardCls } from "../../ui/Card";

export function money(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return "-";
  return `¥${value.toLocaleString("zh-CN", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`;
}

export function bjTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const parts = new Intl.DateTimeFormat("zh-CN", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).formatToParts(date);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  return `${get("year")}-${get("month")}-${get("day")} ${get("hour")}:${get("minute")}`;
}

export function MiniBars({
  data,
  className = "h-8 text-rose-400",
}: {
  data: CloudDailyCost[];
  className?: string;
}) {
  const max = Math.max(1, ...data.map((d) => d.amount));
  if (data.length === 0) return null;
  return (
    <div className={`flex items-end gap-[2px] ${className}`}>
      {data.map((d) => (
        <div
          key={d.date}
          title={`${d.date} ${money(d.amount)}`}
          className="min-w-[3px] flex-1 rounded-sm bg-current opacity-75"
          style={{ height: `${Math.max(3, (d.amount / max) * 100)}%` }}
        />
      ))}
    </div>
  );
}

export function MonthlyBars({ monthly }: { monthly: CloudMonthlyCost[] }) {
  if (monthly.length === 0) return null;
  const max = Math.max(1, ...monthly.map((m) => m.total));
  const cur = currentPeriod();
  return (
    <div className="mt-2 flex h-24 items-end gap-1">
      {monthly.map((m) => (
        <div
          key={m.period}
          className="flex min-w-0 flex-1 flex-col items-center gap-1"
          title={`${m.period} ${money(m.total)}`}
        >
          <div
            className={`w-full rounded-sm ${m.period === cur ? "bg-sky-400" : "bg-ink-600"}`}
            style={{ height: `${Math.max(2, (m.total / max) * 72)}px` }}
          />
          <span className="truncate text-[9px] text-slate-500">{m.period.slice(5)}月</span>
        </div>
      ))}
    </div>
  );
}

/** Only main resources count; free auto-renew promo plans are hidden. */
export function isVisibleRenewal(r: CloudRenewalItem): boolean {
  return r.is_main && !(r.auto_renew && r.price != null && r.price <= 0.005);
}

export function RenewalRow({ item }: { item: CloudRenewalItem }) {
  const dayLabel =
    item.days_left < 0
      ? `已过期 ${Math.abs(item.days_left)} 天`
      : item.days_left === 0
        ? "今天到期"
        : `剩余 ${item.days_left} 天`;
  const dayCls =
    item.days_left < 0
      ? "text-slate-500"
      : item.days_left <= 7
        ? "text-rose-300"
        : item.days_left <= 30
          ? "text-amber-300"
          : "text-sky-300";
  return (
    <tr className="border-t border-ink-800 align-top">
      <td className="py-1 pr-2">
        <div className="max-w-[180px] truncate text-slate-200" title={item.name}>
          {item.name}
        </div>
        <div className="truncate text-[10px] text-slate-500" title={item.spec ?? ""}>
          {item.spec ?? "-"}
          {item.region ? ` · ${item.region}` : ""}
        </div>
      </td>
      <td className="py-1 pr-2 text-slate-400">
        <div>{item.service_type}</div>
        <div className="text-[10px] text-slate-500">{item.resource_type}</div>
      </td>
      <td className="py-1 pr-2">
        <div className="text-slate-300">{bjTime(item.expire_time)}</div>
        <div className={`text-[10px] ${dayCls}`}>{dayLabel}</div>
      </td>
      <td className="py-1 pr-2">
        <span
          className={`rounded px-1 py-0.5 text-[10px] ${
            item.auto_renew ? "bg-sky-900/50 text-sky-300" : "bg-ink-800 text-slate-400"
          }`}
        >
          {item.expire_policy_label}
        </span>
      </td>
      <td className="py-1 text-right">
        {item.price != null ? (
          <span className="text-slate-200">{money(item.price)}</span>
        ) : item.quote_error ? (
          <span className="text-[10px] text-amber-400">{item.quote_error}</span>
        ) : (
          <span className="text-slate-500">-</span>
        )}
      </td>
    </tr>
  );
}

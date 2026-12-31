import { useMemo, useState } from "react";
import type { CloudFinanceOverview } from "../model";
import { RenewalRow, cardCls, isVisibleRenewal, money } from "./shared";

export function RenewalBalanceCards({ overview }: { overview: CloudFinanceOverview }) {
  const [renewalTab, setRenewalTab] = useState<"7" | "30" | "60" | "expired">("30");
  const renewalItems = useMemo(() => {
    return overview.renewals.filter(isVisibleRenewal).filter((r) => {
      if (renewalTab === "expired") return r.days_left < 0;
      const limit = Number(renewalTab);
      return r.days_left >= 0 && r.days_left <= limit;
    });
  }, [overview.renewals, renewalTab]);
  const balance = overview.balance;
  const advice = overview.balance_advice;

  return (
    <>
      {/* ===================== 续费提醒 + 余额充值 ===================== */}
      <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
        {/* 续费提醒 */}
        <div className={cardCls}>
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm font-medium text-slate-200">续费提醒</span>
            <span className="text-[11px] text-slate-400">
              30 天内到期：{money(overview.renewals_30d_total)}（自动续费{" "}
              {money(overview.renewals_30d_auto_total)} / 手动{" "}
              {money(overview.renewals_30d_manual_total)}）
            </span>
          </div>
          {overview.renewals_error ? (
            <div className="whitespace-pre-wrap break-all text-[11px] text-rose-300">
              {overview.renewals_error}
            </div>
          ) : (
            <>
              <div className="mb-2 flex flex-wrap items-center gap-1">
                {(
                  [
                    ["7", "7 天内"],
                    ["30", "30 天内"],
                    ["60", "60 天内"],
                    ["expired", "已过期"],
                  ] as const
                ).map(([value, label]) => {
                  const count = overview.renewals.filter(isVisibleRenewal).filter((r) => {
                    if (value === "expired") return r.days_left < 0;
                    return r.days_left >= 0 && r.days_left <= Number(value);
                  }).length;
                  const active = renewalTab === value;
                  return (
                    <button
                      key={value}
                      type="button"
                      onClick={() => setRenewalTab(value)}
                      className={`rounded px-2 py-0.5 text-[11px] ${
                        active
                          ? "bg-sky-500/20 text-sky-300"
                          : "bg-ink-800 text-slate-400 hover:text-slate-200"
                      }`}
                    >
                      {label}（{count}）
                    </button>
                  );
                })}
              </div>
              {overview.renewal_quote_error && (
                <div className="mb-1 text-[10px] text-amber-400">
                  续费询价失败（金额未显示）：{overview.renewal_quote_error}
                </div>
              )}
              {renewalItems.length === 0 ? (
                <div className="py-4 text-center text-[11px] text-slate-500">
                  该时间范围内没有到期包周期资源
                </div>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full min-w-[560px] text-left text-[11px]">
                    <thead className="text-slate-500">
                      <tr>
                        <th className="py-1 pr-2 font-normal">资源</th>
                        <th className="py-1 pr-2 font-normal">类型</th>
                        <th className="py-1 pr-2 font-normal">到期时间</th>
                        <th className="py-1 pr-2 font-normal">策略</th>
                        <th className="py-1 text-right font-normal">预估续费/月</th>
                      </tr>
                    </thead>
                    <tbody>
                      {renewalItems.map((item) => (
                        <RenewalRow key={`${item.resource_id}-${item.expire_time}`} item={item} />
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </>
          )}
        </div>

        {/* 余额与充值建议 */}
        <div className={cardCls}>
          <div className="mb-2 flex items-center justify-between">
            <span className="text-sm font-medium text-slate-200">余额与按量付费</span>
            <span className="text-[10px] text-slate-500">按需项目从账户余额扣款</span>
          </div>
          {overview.balance_error || !balance ? (
            <div className="whitespace-pre-wrap break-all text-[11px] text-rose-300">
              {overview.balance_error ?? "未获取到账户余额"}
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-end gap-x-6 gap-y-2">
                <div>
                  <div className="text-[10px] text-slate-500">现金余额</div>
                  <div className="text-2xl font-semibold text-sky-300">
                    {money(balance.cash)}{" "}
                    <span className="text-xs font-normal text-slate-400">{balance.currency}</span>
                  </div>
                </div>
                <div className="grid grid-cols-2 gap-x-4 gap-y-1 text-[11px]">
                  <span className="text-slate-500">
                    信用额度 <span className="text-slate-300">{money(balance.credit)}</span>
                  </span>
                  <span className="text-slate-500">
                    代金券 <span className="text-slate-300">{money(balance.voucher)}</span>
                  </span>
                  <span className="text-slate-500">
                    保证金 <span className="text-slate-300">{money(balance.deposit)}</span>
                  </span>
                  <span className="text-slate-500">
                    欠费{" "}
                    <span className={balance.debt > 0.01 ? "text-rose-300" : "text-slate-300"}>
                      {money(balance.debt)}
                    </span>
                  </span>
                </div>
              </div>

              {advice && (
                <div
                  className={`mt-2 rounded border p-2 text-[11px] ${
                    advice.level === "danger"
                      ? "border-rose-600/60 bg-rose-950/30 text-rose-200"
                      : advice.level === "warn"
                        ? "border-amber-600/50 bg-amber-950/20 text-amber-200"
                        : "border-emerald-700/50 bg-emerald-950/20 text-emerald-200"
                  }`}
                >
                  <div className="font-medium">{advice.message}</div>
                  <div className="mt-1 grid grid-cols-2 gap-x-4 gap-y-0.5 text-[10px] opacity-90">
                    <span>近 7 天典型按需日耗：{money(advice.daily_avg)}</span>
                    <span>
                      可支撑：{advice.days_left != null ? `${advice.days_left.toFixed(1)} 天` : "-"}
                    </span>
                    <span>未来 30 天预计支出：{money(advice.next_30d_spend)}</span>
                    <span>30 天内自动续费：{money(advice.auto_renew_30d)}</span>
                  </div>
                  {advice.suggested_topup > 0.01 && (
                    <div className="mt-1 text-sm font-semibold text-rose-200">
                      建议充值：{money(advice.suggested_topup)}
                    </div>
                  )}
                  <div className="mt-1 text-[10px] opacity-70">
                    建议充值 = max(0, 近 7 天典型按需日耗 × 30 + 30 天内自动续费 − 现金余额)；
                    日耗只统计按需计费并取近 7 天中位数，避免一次性购买干扰。
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}

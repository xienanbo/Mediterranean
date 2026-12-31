import { useMemo } from "react";
import type { CloudCostSpike, CloudFinanceOverview } from "../model";
import { MiniBars, money } from "./shared";

export function SpikeAlertCard({ overview }: { overview: CloudFinanceOverview }) {
  const spikeGroups = useMemo(() => {
    const map = new Map<string, CloudCostSpike[]>();
    for (const spike of overview.spikes) {
      const list = map.get(spike.date) ?? [];
      list.push(spike);
      map.set(spike.date, list);
    }
    return Array.from(map.entries()).sort((a, b) => b[0].localeCompare(a[0]));
  }, [overview.spikes]);

  return (
    <>
      {/* ===================== 按需费用异常告警（最重要，置顶） ===================== */}
      {overview.spike_error ? (
        <div className="rounded-lg border border-amber-700/60 bg-amber-950/20 p-3 text-xs text-amber-300">
          <div className="mb-1 text-sm font-medium">按需费用异常监测不可用</div>
          <div className="whitespace-pre-wrap break-all">{overview.spike_error}</div>
        </div>
      ) : spikeGroups.length > 0 ? (
        <div className="rounded-lg border-2 border-rose-500/60 bg-rose-950/25 p-3">
          <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="text-lg leading-none text-rose-400">⚠</span>
              <span className="text-base font-semibold text-rose-200">按需费用异常告警</span>
              <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[11px] text-rose-300">
                最近结算日 {overview.spike_last_date ?? "-"} 发现 {overview.spikes.length} 项
              </span>
            </div>
            <span className="text-[10px] text-slate-500">
              最近一日按需合计 {money(overview.spike_last_total)} · 前 7 日按需日均{" "}
              {money(overview.spike_baseline)}
            </span>
          </div>
          <div className="mb-2 text-[10px] text-slate-500">
            规则：只统计按需计费；已有按需产品当日 ≥ 前 7 日均值 × 1.5 且增加 ≥ ¥10，或过去 30
            天从未产生按需费用的产品当日 ≥ ¥1，触发告警。 包年包月/续费等一次性购买不计入告警。
          </div>
          <div className="space-y-2">
            {spikeGroups.map(([date, items]) => (
              <div key={date} className="rounded border border-rose-800/50 bg-ink-950/60 p-2">
                <div className="mb-1 flex items-center justify-between text-[11px]">
                  <span className="font-medium text-rose-200">{date}</span>
                  <span className="text-[10px] text-slate-500">
                    合计增加 {money(items.reduce((sum, s) => sum + s.delta, 0))}
                  </span>
                </div>
                <div className="space-y-1.5">
                  {items.map((spike) => (
                    <div
                      key={`${spike.date}-${spike.product}`}
                      className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px]"
                    >
                      <span
                        className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] ${
                          spike.kind === "new"
                            ? "bg-violet-500/25 text-violet-200"
                            : spike.severity === "high"
                              ? "bg-rose-500/25 text-rose-200"
                              : "bg-amber-500/20 text-amber-200"
                        }`}
                      >
                        {spike.kind === "new"
                          ? "新增按需"
                          : `按需突增${spike.severity === "high" ? "·高" : ""}`}
                      </span>
                      <span className="w-40 shrink-0 truncate text-slate-200" title={spike.product}>
                        {spike.product}
                      </span>
                      <span className="font-semibold text-rose-300">
                        当日 {money(spike.amount)}
                      </span>
                      {spike.kind === "new" ? (
                        <span className="text-slate-400">
                          过去 30 天没有按需消耗，属新增按需计费
                        </span>
                      ) : spike.baseline > 0.001 ? (
                        <>
                          <span className="text-slate-400">前 7 日均 {money(spike.baseline)}</span>
                          <span className="text-rose-300">
                            增加 {money(spike.delta)}（+{Math.round((spike.ratio - 1) * 100)}% /{" "}
                            {spike.ratio} 倍）
                          </span>
                        </>
                      ) : (
                        <span className="text-slate-400">近 7 天无按需消耗，当日重新出现</span>
                      )}
                      <MiniBars data={spike.history} className="ml-auto h-6 w-28 text-rose-400" />
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
          {overview.prepaid_30d_total > 0.005 && (
            <div className="mt-2 text-[10px] text-slate-500">
              近 30 天包年包月/一次性支出 {money(overview.prepaid_30d_total)}
              （属计划性购买，不计入告警）。
            </div>
          )}
        </div>
      ) : (
        <div className="rounded-lg border border-emerald-700/50 bg-emerald-950/20 p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="text-base text-emerald-400">✓</span>
              <span className="text-sm font-medium text-emerald-200">最近结算日按需费用无异常</span>
            </div>
            {overview.daily_total.length > 0 && (
              <MiniBars data={overview.daily_total} className="h-7 w-48 text-emerald-400" />
            )}
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            数据截至 {overview.spike_last_date ?? "-"}：最近一日按需合计{" "}
            {money(overview.spike_last_total)}，前 7 日按需日均 {money(overview.spike_baseline)}
            。只统计按需计费：已有按需产品 ≥ 1.5 倍且增加 ≥ ¥10，或过去 30
            天从未出现过的按需产品当日 ≥ ¥1 会告警；包年包月/续费购买不计入。
          </div>
          {overview.prepaid_30d_total > 0.005 && (
            <div className="mt-1 text-[10px] text-slate-500">
              近 30 天包年包月/一次性支出 {money(overview.prepaid_30d_total)}
              （属计划性购买，不计入告警）。
            </div>
          )}
        </div>
      )}
    </>
  );
}

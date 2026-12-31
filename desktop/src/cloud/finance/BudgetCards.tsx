import type { CloudFinanceOverview } from "../model";
import { MonthlyBars, cardCls, money } from "./shared";

export function BudgetCards({ overview }: { overview: CloudFinanceOverview }) {
  const nextMonth = overview.budget_next_month;
  const nextYear = overview.budget_next_year;

  return (
    <>
      {/* ===================== 次月预算 + 次年预算 ===================== */}
      <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
        <div className={cardCls}>
          <div className="mb-2 flex items-center justify-between">
            <span className="text-sm font-medium text-slate-200">次月预算建议</span>
            {nextMonth && (
              <span className="text-lg font-semibold text-sky-300">{money(nextMonth.total)}</span>
            )}
          </div>
          {overview.monthly_error ? (
            <div className="whitespace-pre-wrap break-all text-[11px] text-rose-300">
              {overview.monthly_error}
            </div>
          ) : !nextMonth ? (
            <div className="text-[11px] text-slate-500">暂无足够历史账单，无法估算</div>
          ) : (
            <>
              <table className="w-full text-left text-[11px]">
                <thead className="text-slate-500">
                  <tr>
                    <th className="py-1 pr-2 font-normal">项目</th>
                    <th className="w-28 py-1 pr-2 text-right font-normal">金额</th>
                    <th className="py-1 font-normal">说明</th>
                  </tr>
                </thead>
                <tbody>
                  {nextMonth.lines.map((line) => (
                    <tr key={line.label} className="border-t border-ink-800">
                      <td className="py-1 pr-2 text-slate-300">{line.label}</td>
                      <td className="py-1 pr-2 text-right text-slate-200">{money(line.amount)}</td>
                      <td className="py-1 text-[10px] text-slate-500">{line.note}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <div className="mt-1 text-[10px] text-slate-500">{nextMonth.note}</div>
              {overview.monthly.length > 0 && (
                <div>
                  <div className="mt-2 text-[10px] text-slate-500">
                    近 {overview.monthly.length} 个月实际成本
                  </div>
                  <MonthlyBars monthly={overview.monthly} />
                </div>
              )}
            </>
          )}
        </div>

        <div className={cardCls}>
          <details>
            <summary className="flex cursor-pointer items-center justify-between gap-2 text-sm text-slate-200">
              <span className="font-medium">次年预算预估（不常用）</span>
              <span className="text-base font-semibold text-slate-300">
                {nextYear ? money(nextYear.total) : "-"}
              </span>
            </summary>
            {overview.monthly_error ? (
              <div className="mt-2 whitespace-pre-wrap break-all text-[11px] text-rose-300">
                {overview.monthly_error}
              </div>
            ) : !nextYear ? (
              <div className="mt-2 text-[11px] text-slate-500">暂无足够历史账单，无法估算</div>
            ) : (
              <div className="mt-2">
                <table className="w-full text-left text-[11px]">
                  <thead className="text-slate-500">
                    <tr>
                      <th className="py-1 pr-2 font-normal">项目</th>
                      <th className="w-28 py-1 pr-2 text-right font-normal">金额</th>
                      <th className="py-1 font-normal">说明</th>
                    </tr>
                  </thead>
                  <tbody>
                    {nextYear.lines.map((line) => (
                      <tr key={line.label} className="border-t border-ink-800">
                        <td className="py-1 pr-2 text-slate-300">{line.label}</td>
                        <td className="py-1 pr-2 text-right text-slate-200">
                          {money(line.amount)}
                        </td>
                        <td className="py-1 text-[10px] text-slate-500">{line.note}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                <div className="mt-1 text-[10px] text-slate-500">{nextYear.note}</div>
              </div>
            )}
          </details>
        </div>
      </div>
    </>
  );
}

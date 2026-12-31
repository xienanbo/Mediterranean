import type { CloudFinanceOverview } from "../model";
import { cardCls, money } from "./shared";

export function RankingCard({ overview }: { overview: CloudFinanceOverview }) {
  return (
    <>
      {/* ===================== 钱花在哪：产品/资源排行（最后，次要） ===================== */}
      <div className={cardCls}>
        <div className="mb-2 flex items-center justify-between">
          <span className="text-sm font-medium text-slate-200">钱花在哪 · 本月产品与资源排行</span>
          <span className="text-[10px] text-slate-500">
            数据口径：华为云成本中心原始成本（应付）
          </span>
        </div>
        {overview.ranking_error && overview.ranking_resources.length === 0 && (
          <div className="mb-2 whitespace-pre-wrap break-all text-[11px] text-rose-300">
            {overview.ranking_error}
          </div>
        )}
        <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
          <div>
            <div className="mb-1 text-[11px] font-medium text-slate-400">按产品</div>
            {overview.ranking_products.length === 0 ? (
              <div className="text-[11px] text-slate-500">暂无本月产品费用数据</div>
            ) : (
              <div className="space-y-1">
                {overview.ranking_products.slice(0, 10).map((item) => {
                  const total = overview.ranking_products.reduce((sum, p) => sum + p.amount, 0);
                  const pct = total > 0 ? (item.amount / total) * 100 : 0;
                  return (
                    <div key={item.product} className="text-[11px]">
                      <div className="flex items-center justify-between gap-2">
                        <span className="truncate text-slate-300">{item.product}</span>
                        <span className="shrink-0 text-slate-400">
                          {money(item.amount)}
                          <span className="ml-1 text-[10px] text-slate-500">{pct.toFixed(1)}%</span>
                        </span>
                      </div>
                      <div className="mt-0.5 h-1.5 w-full rounded bg-ink-800">
                        <div
                          className="h-1.5 rounded bg-sky-500/70"
                          style={{ width: `${Math.max(1, pct)}%` }}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
          <div>
            <div className="mb-1 text-[11px] font-medium text-slate-400">
              最贵资源 TOP {Math.min(20, overview.ranking_resources.length)}
            </div>
            {overview.ranking_resources.length === 0 ? (
              <div className="text-[11px] text-slate-500">暂无本月资源费用数据</div>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full text-left text-[11px]">
                  <thead className="text-slate-500">
                    <tr>
                      <th className="py-1 pr-2 font-normal">资源</th>
                      <th className="py-1 pr-2 font-normal">类型</th>
                      <th className="py-1 pr-2 text-right font-normal">金额</th>
                      <th className="py-1 text-right font-normal">占比</th>
                    </tr>
                  </thead>
                  <tbody>
                    {overview.ranking_resources.map((item) => (
                      <tr key={item.resource_id} className="border-t border-ink-800">
                        <td className="max-w-[220px] py-1 pr-2">
                          <div className="truncate text-slate-200" title={item.name}>
                            {item.name}
                          </div>
                          <div
                            className="truncate font-mono text-[9px] text-slate-600"
                            title={item.resource_id}
                          >
                            {item.resource_id}
                          </div>
                        </td>
                        <td className="py-1 pr-2 text-slate-500">{item.resource_type ?? "-"}</td>
                        <td className="py-1 pr-2 text-right text-slate-300">
                          {money(item.amount)}
                        </td>
                        <td className="py-1 text-right text-slate-500">{item.share.toFixed(1)}%</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </div>
      </div>
    </>
  );
}

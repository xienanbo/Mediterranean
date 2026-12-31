import { useCallback, useEffect, useState } from "react";
import { getCloudFinance } from "../api/cloud";
import { toErrorMessage } from "../api/errors";
import { useDataChanged } from "../hooks/useDataChanged";
import { formatTime } from "../lib/format";
import { triggerTask } from "../lib/scheduler";
import { btnGhostCls } from "../lib/ui";
import { providerLabel } from "./model";
import type { CloudAccount, CloudFinanceOverview } from "./model";
import { SpikeAlertCard } from "./finance/SpikeAlertCard";
import { RenewalBalanceCards } from "./finance/RenewalBalanceCards";
import { BudgetCards } from "./finance/BudgetCards";
import { RankingCard } from "./finance/RankingCard";
import { cardCls } from "./finance/shared";

interface CloudFinancePanelProps {
  account: CloudAccount;
}

export default function CloudFinancePanel({ account }: CloudFinancePanelProps) {
  const [overview, setOverview] = useState<CloudFinanceOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadCached = useCallback(async () => {
    try {
      const cached = await getCloudFinance(account.id, false);
      if (cached) setOverview(cached);
      setError(null);
      return cached;
    } catch (err) {
      setError(toErrorMessage(err));
      return null;
    }
  }, [account.id]);

  const refresh = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      await triggerTask("cloud.finance", { accountId: account.id }, true);
      await loadCached();
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setLoading(false);
    }
  }, [account.id, loadCached]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      setLoading(true);
      setError(null);
      try {
        const cached = await getCloudFinance(account.id, false);
        if (cancelled) return;
        if (cached) {
          setOverview(cached);
        } else {
          await triggerTask("cloud.finance", { accountId: account.id }, true);
          const fresh = await getCloudFinance(account.id, false);
          if (!cancelled && fresh) setOverview(fresh);
        }
      } catch (err) {
        if (!cancelled) setError(toErrorMessage(err));
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [account.id]);

  // The backend cloud.finance task refreshes the cache and emits an event.
  useDataChanged(["cloud.finance"], () => {
    void loadCached();
  });

  if (loading && !overview) {
    return (
      <div className={`${cardCls} text-slate-400`}>
        正在加载费用看板…首次刷新会查询华为云余额、包周期到期资源、近 30 天日费用与近 12 个月账单。
      </div>
    );
  }

  if (error && !overview) {
    return (
      <div className="rounded-lg border border-rose-700/60 bg-rose-950/30 p-3 text-xs text-rose-300">
        <div className="mb-2 font-medium">费用看板加载失败</div>
        <div className="whitespace-pre-wrap break-all">{error}</div>
        <button onClick={() => void refresh()} className={`${btnGhostCls} mt-2`}>
          重试
        </button>
      </div>
    );
  }

  if (!overview) return null;

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-xs text-slate-400">
          费用看板 · {providerLabel(account.provider)}（{account.name}）
          <span className="ml-2 text-[10px] text-slate-500">
            数据获取于 {formatTime(overview.fetched_at)}
            {loading ? " · 正在刷新…" : ""}
          </span>
        </div>
        <button onClick={() => void refresh()} disabled={loading} className={btnGhostCls}>
          {loading ? "刷新中…" : "刷新费用"}
        </button>
      </div>

      <SpikeAlertCard overview={overview} />
      <RenewalBalanceCards overview={overview} />
      <BudgetCards overview={overview} />
      <RankingCard overview={overview} />

      {overview.errors.length > 0 && (
        <div className="rounded border border-amber-700/50 bg-amber-950/20 p-2 text-[10px] text-amber-300">
          <div className="mb-1 font-medium">部分数据获取失败（其余内容正常展示）</div>
          {overview.errors.map((msg) => (
            <div key={msg} className="whitespace-pre-wrap break-all">
              · {msg}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

import CodeBlock from "../CodeBlock";
import type { ApprovalRequest } from "../api/types";

export function ApprovalModal({
  activeApproval,
  pendingCount,
  busy,
  onRespond,
}: {
  activeApproval: ApprovalRequest;
  pendingCount: number;
  busy: boolean;
  onRespond: (approval: ApprovalRequest, approved: boolean) => void | Promise<void>;
}) {
  return (
    <>
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-2xl overflow-hidden rounded-xl border border-amber-700/60 bg-ink-900 shadow-2xl">
            <div className="flex items-center gap-3 border-b border-ink-700 bg-amber-950/30 px-5 py-3.5">
              <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-base font-bold text-amber-300">
                !
              </span>
              <div className="min-w-0">
                <div className="text-base font-medium text-amber-300">
                  CLI / AI 请求执行高危命令
                </div>
                <div className="text-[11px] text-amber-200/60">
                  {pendingCount > 1
                    ? `共有 ${pendingCount} 条待审批，逐条处理；批准后调用方需用 approval_id 重试同一条命令`
                    : "批准后调用方需用 approval_id 重试同一条命令（30 分钟内有效，仅可使用一次）"}
                </div>
              </div>
            </div>
            <div className="space-y-3 px-5 py-4 text-sm">
              <div className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
                <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                  <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                    目标主机
                  </div>
                  <div className="truncate font-mono text-slate-200">
                    {activeApproval.target}
                  </div>
                </div>
                <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                  <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                    命中规则
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="rounded bg-rose-900/40 px-1.5 py-0.5 font-mono text-[10px] text-rose-300">
                      {activeApproval.rule_id}
                    </span>
                    <span className="text-slate-300">{activeApproval.reason}</span>
                  </div>
                </div>
              </div>
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="text-xs text-slate-400">即将执行的命令</span>
                  <span className="rounded bg-rose-900/40 px-1.5 py-0.5 text-[10px] text-rose-300">
                    高危需确认
                  </span>
                </div>
                <CodeBlock
                  code={activeApproval.command}
                  mode="shell"
                  maxHeightClass="max-h-64"
                />
              </div>
              <div className="font-mono text-[10px] text-slate-500">
                approval_id: {activeApproval.id}
              </div>
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-ink-700 bg-ink-950/60 px-5 py-3">
              <button
                disabled={busy}
                onClick={() => void onRespond(activeApproval, false)}
                className="rounded-lg border border-ink-600 px-4 py-1.5 text-sm text-slate-300 hover:bg-ink-800 disabled:opacity-50"
              >
                拒绝
              </button>
              <button
                disabled={busy}
                onClick={() => void onRespond(activeApproval, true)}
                className="rounded-lg bg-amber-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-amber-500 disabled:opacity-50"
              >
                允许执行
              </button>
            </div>
          </div>
        </div>
    </>
  );
}

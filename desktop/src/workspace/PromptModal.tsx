import CodeBlock from "../CodeBlock";
import type { PromptEvent } from "../api/types";

export function PromptModal({
  prompt,
  onRespond,
}: {
  prompt: PromptEvent;
  onRespond: (approved: boolean) => void | Promise<void>;
}) {
  return (
    <>
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-2xl overflow-hidden rounded-xl border border-ink-600 bg-ink-900 shadow-2xl">
            <div className="flex items-center gap-3 border-b border-ink-700 bg-amber-950/30 px-5 py-3.5">
              <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-base font-bold text-amber-300">
                !
              </span>
              <div className="min-w-0">
                <div className="text-base font-medium text-amber-300">
                  {prompt.title}
                </div>
                <div className="text-[11px] text-amber-200/60">
                  {prompt.kind === "confirm"
                    ? "该命令命中高危规则，需要你确认后才会在当前主会话上执行"
                    : "请确认是否继续"}
                </div>
              </div>
            </div>
            <div className="space-y-3 px-5 py-4 text-sm">
              {prompt.kind === "confirm" && prompt.command ? (
                <>
                  <div className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
                    <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                      <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                        目标主机
                      </div>
                      <div className="truncate font-mono text-slate-200">
                        {prompt.host ?? "-"}
                      </div>
                    </div>
                    <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                      <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                        命中规则
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="rounded bg-rose-900/40 px-1.5 py-0.5 font-mono text-[10px] text-rose-300">
                          {prompt.rule_id ?? "-"}
                        </span>
                        <span className="text-slate-300">
                          {prompt.reason ?? ""}
                        </span>
                      </div>
                    </div>
                  </div>
                  <div>
                    <div className="mb-1.5 flex items-center justify-between">
                      <span className="text-xs text-slate-400">
                        即将执行的命令
                      </span>
                      <span className="rounded bg-rose-900/40 px-1.5 py-0.5 text-[10px] text-rose-300">
                        高危需确认
                      </span>
                    </div>
                    <CodeBlock
                      code={prompt.command}
                      mode="shell"
                      maxHeightClass="max-h-64"
                    />
                  </div>
                </>
              ) : (
                <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded-lg border border-ink-700 bg-ink-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
                  {prompt.message}
                </pre>
              )}
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-ink-700 bg-ink-950/60 px-5 py-3">
              <button
                onClick={() => onRespond(false)}
                className="rounded-lg border border-ink-600 px-4 py-1.5 text-sm text-slate-300 hover:bg-ink-800"
              >
                拒绝
              </button>
              <button
                onClick={() => onRespond(true)}
                className="rounded-lg bg-amber-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-amber-500"
              >
                允许执行
              </button>
            </div>
          </div>
        </div>
    </>
  );
}

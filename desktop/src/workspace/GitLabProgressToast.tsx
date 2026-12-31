import type { GitLabSyncProgress } from "../api/types";

export function GitLabProgressToast({ progress }: { progress: GitLabSyncProgress }) {
  return (
    <>
        <div className="fixed bottom-3 right-3 z-[140] w-80 rounded-lg border border-ink-600 bg-ink-900 p-3 text-xs shadow-2xl">
          <div className="flex items-center justify-between gap-2">
            <span className="min-w-0 truncate font-medium text-sky-300">
              {progress.message}
            </span>
            <span className="shrink-0 text-[10px] text-slate-500">
              {progress.phase === "listing"
                ? "读取中…"
                : progress.total > 0
                  ? `${Math.min(progress.processed, progress.total)}/${progress.total}`
                  : ""}
            </span>
          </div>
          <div className="mt-2 h-1.5 overflow-hidden rounded bg-ink-800">
            {progress.phase === "listing" ? (
              <div className="h-full w-full animate-pulse bg-sky-500/60" />
            ) : (
              <div
                className="h-full bg-sky-500 transition-all"
                style={{
                  width: `${
                    progress.phase === "done"
                      ? 100
                      : progress.total > 0
                        ? Math.min(
                            100,
                            Math.round(
                              (progress.processed / progress.total) * 100,
                            ),
                          )
                        : 0
                  }%`,
                }}
              />
            )}
          </div>
          <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[10px] text-slate-500">
            <span>新克隆 {progress.cloned}</span>
            <span>纳入已有 {progress.adopted}</span>
            <span>失败 {progress.failed}</span>
          </div>
        </div>
    </>
  );
}

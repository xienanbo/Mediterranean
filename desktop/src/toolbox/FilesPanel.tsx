import { useCallback, useEffect, useState } from "react";
import { btnCls, btnGhostCls, inputCls } from "../lib/ui";
import type { Host } from "../workspace/types";
import {
  callModule,
  ErrorBox,
  type FileEntry,
  formatBytes,
  joinPath,
  parentPath,
} from "./common";

export default function FilesPanel({
  host,
  sessionId,
}: {
  host: Host;
  sessionId?: string | null;
}) {
  const [path, setPath] = useState("~");
  const [inputPath, setInputPath] = useState("~");
  const [entries, setEntries] = useState<FileEntry[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(
    async (target: string) => {
      setBusy(true);
      setError(null);
      setNotice(null);
      setSelected(null);
      try {
        const res = await callModule<{ path: string; entries: FileEntry[] }>(
          host.id,
          sessionId,
          "files",
          { action: "list", path: target },
        );
        setPath(res.path);
        setInputPath(res.path);
        setEntries(res.entries);
      } catch (err) {
        setError(String(err));
      } finally {
        setBusy(false);
      }
    },
    [host.id, sessionId],
  );

  useEffect(() => {
    load("~");
  }, [load]);

  async function downloadSelected() {
    if (!selected) return;
    const remote = joinPath(path, selected);
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await callModule<{ local_path: string; saved_bytes: number }>(
        host.id,
        sessionId,
        "files",
        { action: "download", path: remote },
      );
      setNotice(`已下载到本机：${res.local_path}（${formatBytes(res.saved_bytes)}）`);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-2">
      <div className="flex gap-1.5">
        <input
          className={inputCls}
          value={inputPath}
          onChange={(e) => setInputPath(e.target.value)}
          placeholder="远程目录路径，支持 ~"
          onKeyDown={(e) => {
            if (e.key === "Enter") load(inputPath.trim() || "~");
          }}
        />
        <button onClick={() => load(inputPath.trim() || "~")} disabled={busy} className={btnGhostCls}>
          前往
        </button>
        <button
          onClick={() => load(parentPath(path))}
          disabled={busy || path === "/" || path === "~"}
          className={btnGhostCls}
        >
          上级
        </button>
      </div>
      <div className="flex items-center justify-between">
        <span className="font-mono text-[11px] text-slate-400">📂 {path}</span>
        <div className="flex gap-1.5">
          <button onClick={() => load(path)} disabled={busy} className={btnGhostCls}>
            刷新
          </button>
          <button onClick={downloadSelected} disabled={busy || !selected} className={btnCls}>
            下载选中
          </button>
        </div>
      </div>
      {notice && (
        <div className="break-all rounded border border-sky-800 bg-sky-950/40 p-2 text-sky-300">
          {notice}
        </div>
      )}
      <ErrorBox message={error} />
      <div className="max-h-80 overflow-auto rounded border border-ink-700 bg-ink-950">
        {entries === null && (
          <div className="p-3 text-center text-slate-500">{busy ? "加载中…" : "无内容"}</div>
        )}
        {entries !== null && entries.length === 0 && (
          <div className="p-3 text-center text-slate-500">空目录</div>
        )}
        {entries?.map((entry) => {
          const isSelected = selected === entry.name;
          return (
            <div
              key={entry.name}
              className={`flex cursor-pointer items-center justify-between border-t border-ink-800 px-2 py-1.5 first:border-t-0 hover:bg-ink-800 ${
                isSelected ? "bg-sky-900/40" : ""
              }`}
              onClick={() => {
                if (entry.kind === "dir") {
                  load(joinPath(path, entry.name));
                } else {
                  setSelected(entry.name);
                }
              }}
            >
              <span className="truncate font-mono text-[11px] text-slate-300">
                {entry.kind === "dir" ? "📁 " : entry.kind === "link" ? "🔗 " : "📄 "}
                {entry.name}
              </span>
              <span className="ml-2 shrink-0 text-[10px] text-slate-500">
                {entry.kind === "dir"
                  ? "目录"
                  : `${formatBytes(entry.size_bytes)} · ${
                      entry.modified_epoch !== null
                        ? new Date(entry.modified_epoch * 1000).toLocaleString()
                        : "-"
                    }`}
              </span>
            </div>
          );
        })}
      </div>
      <div className="text-[10px] text-slate-500">
        下载默认保存到本机下载目录（重名自动加序号），单文件默认上限 5 MiB。
      </div>
    </div>
  );
}

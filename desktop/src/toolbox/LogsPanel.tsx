import { useState } from "react";
import { btnCls, btnGhostCls, inputCls } from "../lib/ui";
import { formatTerminalTranscript } from "../CodeBlock";
import type { Host } from "../workspace/types";
import {
  callModule,
  ErrorBox,
  type FileEntry,
  formatBytes,
  joinPath,
  parentPath,
} from "./common";

interface LogResult {
  path: string;
  requested_lines: number;
  keyword: string | null;
  line_count: number;
  lines: string[];
}

export default function LogsPanel({
  host,
  sessionId,
  onTerminalOutput,
}: {
  host: Host;
  sessionId?: string | null;
  onTerminalOutput?: (text: string) => void;
}) {
  const [dirPath, setDirPath] = useState("/var/log");
  const [entries, setEntries] = useState<FileEntry[] | null>(null);
  const [filePath, setFilePath] = useState("");
  const [lines, setLines] = useState("200");
  const [keyword, setKeyword] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function listDir() {
    setError(null);
    setBusy(true);
    try {
      const res = await callModule<{ entries: FileEntry[] }>(
        host.id,
        sessionId,
        "files",
        {
          action: "list",
          path: dirPath,
        },
      );
      setEntries(res.entries);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function viewLog() {
    setError(null);
    setNotice(null);
    if (!filePath.trim()) {
      setError("请先选择或填写日志文件路径");
      return;
    }
    const lineCount = Number(lines);
    if (!Number.isInteger(lineCount) || lineCount < 1 || lineCount > 5000) {
      setError("行数需为 1-5000 的整数");
      return;
    }
    setBusy(true);
    try {
      const res = await callModule<LogResult>(host.id, sessionId, "log-view", {
        path: filePath.trim(),
        lines: lineCount,
        keyword: keyword.trim() || undefined,
      });
      const displayCmd = `tail -n ${lineCount} -- ${res.path}${
        res.keyword ? `  # 关键字: ${res.keyword}` : ""
      }`;
      if (onTerminalOutput) {
        onTerminalOutput(
          formatTerminalTranscript(displayCmd, res.lines.join("\n"), "", 0),
        );
        setNotice(`已在当前主会话输出 ${res.line_count} 行日志`);
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function downloadLog() {
    setError(null);
    setNotice(null);
    if (!filePath.trim()) {
      setError("请先选择或填写日志文件路径");
      return;
    }
    setBusy(true);
    try {
      const res = await callModule<{ local_path: string; saved_bytes: number }>(
        host.id,
        sessionId,
        "files",
        { action: "download", path: filePath.trim() },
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
      <div className="text-slate-400">选择日志文件并查看末尾内容</div>
      <div className="flex gap-1.5">
        <input
          className={inputCls}
          value={dirPath}
          onChange={(e) => setDirPath(e.target.value)}
          placeholder="日志目录，如 /var/log"
        />
        <button onClick={listDir} disabled={busy} className={btnGhostCls}>
          列出
        </button>
      </div>
      {entries !== null && (
        <div className="max-h-44 overflow-auto rounded border border-ink-700 bg-ink-950">
          {entries.length === 0 && (
            <div className="p-2 text-slate-500">目录为空或无法读取</div>
          )}
          {entries.map((entry) => {
            const full = joinPath(dirPath, entry.name);
            const selected = filePath === full;
            return (
              <button
                key={entry.name}
                onClick={() => {
                  if (entry.kind === "dir") {
                    setDirPath(full);
                    setEntries(null);
                    setError(null);
                  } else {
                    setFilePath(full);
                  }
                }}
                className={`flex w-full items-center justify-between px-2 py-1 text-left font-mono text-[11px] hover:bg-ink-800 ${
                  selected ? "bg-sky-900/40 text-sky-300" : "text-slate-300"
                }`}
              >
                <span className="truncate">
                  {entry.kind === "dir" ? "📁 " : entry.kind === "link" ? "🔗 " : "📄 "}
                  {entry.name}
                </span>
                <span className="ml-2 shrink-0 text-[10px] text-slate-500">
                  {entry.kind === "dir" ? "" : formatBytes(entry.size_bytes)}
                </span>
              </button>
            );
          })}
        </div>
      )}
      {entries !== null && dirPath !== "/" && (
        <button
          onClick={() => {
            setDirPath(parentPath(dirPath));
            setEntries(null);
          }}
          className="text-[11px] text-slate-400 hover:text-slate-200"
        >
          ↑ 上一级目录
        </button>
      )}

      <input
        className={inputCls}
        value={filePath}
        onChange={(e) => setFilePath(e.target.value)}
        placeholder="日志文件路径，如 /var/log/syslog"
      />
      <div className="flex gap-1.5">
        <input
          className={`${inputCls} w-24`}
          value={lines}
          onChange={(e) => setLines(e.target.value)}
          placeholder="行数"
        />
        <input
          className={inputCls}
          value={keyword}
          onChange={(e) => setKeyword(e.target.value)}
          placeholder="关键字过滤（可选，不区分大小写）"
        />
      </div>
      <div className="flex gap-1.5">
        <button onClick={viewLog} disabled={busy} className={btnCls}>
          {busy ? "执行中…" : "查看日志"}
        </button>
        <button onClick={downloadLog} disabled={busy} className={btnGhostCls}>
          下载此日志
        </button>
      </div>
      {notice && (
        <div className="break-all rounded border border-sky-800 bg-sky-950/40 p-2 text-sky-300">
          {notice}
        </div>
      )}
      <ErrorBox message={error} />
    </div>
  );
}

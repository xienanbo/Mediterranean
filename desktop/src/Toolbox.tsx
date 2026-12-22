import { useState } from "react";
import type { Host } from "./workspace/types";
import OverviewPanel from "./toolbox/OverviewPanel";
import LogsPanel from "./toolbox/LogsPanel";
import FilesPanel from "./toolbox/FilesPanel";
import ArthasPanel from "./toolbox/ArthasPanel";

export type { Host };

type Tab = "overview" | "logs" | "files" | "arthas";

export default function Toolbox({
  host,
  sessionId,
  onTerminalOutput,
  onClose,
}: {
  host: Host;
  sessionId?: string | null;
  onTerminalOutput?: (text: string) => void;
  onClose: () => void;
}) {
  const [tab, setTab] = useState<Tab>("overview");
  const tabs: { key: Tab; label: string }[] = [
    { key: "overview", label: "系统概览" },
    { key: "logs", label: "日志查看" },
    { key: "files", label: "文件下载" },
    { key: "arthas", label: "Arthas 助手" },
  ];
  return (
    <div className="space-y-2 text-xs">
      <div className="flex items-center justify-between">
        <span className="font-medium text-slate-300">工具箱 · {host.name}</span>
        <button onClick={onClose} className="text-slate-400 hover:text-slate-200">
          关闭
        </button>
      </div>
      <div className="flex gap-1 border-b border-ink-700 pb-1.5">
        {tabs.map((item) => (
          <button
            key={item.key}
            onClick={() => setTab(item.key)}
            className={`rounded px-2 py-1 ${
              tab === item.key
                ? "bg-sky-600 text-white"
                : "text-slate-300 hover:bg-ink-800"
            }`}
          >
            {item.label}
          </button>
        ))}
      </div>
      {tab === "overview" && <OverviewPanel host={host} sessionId={sessionId} />}
      {tab === "logs" && (
        <LogsPanel
          host={host}
          sessionId={sessionId}
          onTerminalOutput={onTerminalOutput}
        />
      )}
      {tab === "files" && <FilesPanel host={host} sessionId={sessionId} />}
      {tab === "arthas" && (
        <ArthasPanel
          host={host}
          sessionId={sessionId}
          onTerminalOutput={onTerminalOutput}
        />
      )}
    </div>
  );
}

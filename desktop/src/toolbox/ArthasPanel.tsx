import { useCallback, useEffect, useState } from "react";
import { btnCls, btnGhostCls, inputCls } from "../lib/ui";
import { formatTerminalTranscript } from "../CodeBlock";
import type { Host } from "../workspace/types";
import { callModule, ErrorBox } from "./common";

interface ArthasStatus {
  action: string;
  java_installed: boolean;
  java_version: string;
  jps_available: boolean;
  jps_output: string[];
  java_processes: { pid: number | string; command: string }[];
  arthas_running: boolean;
  arthas_jars: string[];
}

interface ArthasCommandResult {
  action: string;
  pid: number;
  command: string;
  exit_code: number;
  stdout: string;
  stderr: string;
}

const ARTHAS_PRESETS = [
  { label: "dashboard", command: "dashboard -n 1" },
  { label: "thread 最忙5线程", command: "thread -n 5" },
  { label: "jad 反编译", command: "jad " },
  { label: "trace 方法耗时", command: "trace " },
  { label: "watch 方法出入参", command: "watch " },
  { label: "logger 日志级别", command: "logger" },
];

export default function ArthasPanel({
  host,
  sessionId,
  onTerminalOutput,
}: {
  host: Host;
  sessionId?: string | null;
  onTerminalOutput?: (text: string) => void;
}) {
  const [status, setStatus] = useState<ArthasStatus | null>(null);
  const [selectedPid, setSelectedPid] = useState<string>("");
  const [command, setCommand] = useState("dashboard -n 1");
  const [jar, setJar] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const loadStatus = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await callModule<ArthasStatus>(host.id, sessionId, "arthas", {
        action: "status",
      });
      setStatus(res);
      if (res.java_processes.length > 0 && !selectedPid) {
        setSelectedPid(String(res.java_processes[0].pid));
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }, [host.id, sessionId, selectedPid]);

  useEffect(() => {
    loadStatus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [host.id, sessionId]);

  async function runArthasCommand() {
    setError(null);
    if (!selectedPid) {
      setError("请先选择目标 Java 进程");
      return;
    }
    if (!command.trim()) {
      setError("请填写 Arthas 命令");
      return;
    }
    setBusy(true);
    try {
      const res = await callModule<ArthasCommandResult>(host.id, sessionId, "arthas", {
        action: "command",
        pid: Number(selectedPid),
        command: command.trim(),
        jar: jar.trim() || undefined,
      });
      const jarDisplay = jar.trim() || "~/arthas-boot.jar";
      const displayCmd = `java -jar ${jarDisplay} -c '${res.command}' ${res.pid}`;
      if (onTerminalOutput) {
        onTerminalOutput(
          formatTerminalTranscript(displayCmd, res.stdout, res.stderr, res.exit_code),
        );
      }
    } catch (err) {
      const message = String(err);
      setError(message);
      onTerminalOutput?.(
        `\r\n\x1b[31m[Arthas] ${message}\x1b[0m\r\n`,
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between">
        <span className="text-slate-400">Java / Arthas 环境检测</span>
        <button onClick={loadStatus} disabled={busy} className={btnGhostCls}>
          {busy ? "检测中…" : "重新检测"}
        </button>
      </div>
      <ErrorBox message={error} />
      {status && (
        <div className="space-y-2">
          <div className="rounded border border-ink-700 bg-ink-950 p-2">
            <div className="flex flex-wrap items-center gap-2 text-[11px]">
              <span
                className={`rounded px-1.5 py-0.5 ${
                  status.java_installed
                    ? "bg-emerald-900/50 text-emerald-300"
                    : "bg-rose-900/50 text-rose-300"
                }`}
              >
                {status.java_installed ? "Java 已安装" : "未检测到 Java"}
              </span>
              <span
                className={`rounded px-1.5 py-0.5 ${
                  status.arthas_running
                    ? "bg-sky-900/50 text-sky-300"
                    : "bg-ink-800 text-slate-400"
                }`}
              >
                {status.arthas_running ? "Arthas 运行中" : "Arthas 未运行"}
              </span>
            </div>
            {status.java_version && (
              <pre className="mt-2 whitespace-pre-wrap font-mono text-[10px] text-slate-400">
                {status.java_version}
              </pre>
            )}
            <div className="mt-2 text-[10px] text-slate-500">
              arthas-boot.jar：
              {status.arthas_jars.length > 0
                ? status.arthas_jars.join("，")
                : "未在常见路径找到（可放在 ~/arthas-boot.jar，或直接填写 jar 路径）"}
            </div>
          </div>

          <div className="rounded border border-ink-700 bg-ink-950 p-2">
            <div className="mb-1 text-[11px] text-slate-400">
              Java 进程（{status.java_processes.length}）
            </div>
            {status.java_processes.length === 0 && (
              <div className="text-[11px] text-slate-500">
                未发现运行中的 Java 进程（进程名需为 java）
              </div>
            )}
            <div className="max-h-32 space-y-1 overflow-auto">
              {status.java_processes.map((proc) => (
                <label
                  key={String(proc.pid)}
                  className={`flex cursor-pointer items-start gap-2 rounded px-1.5 py-1 font-mono text-[11px] ${
                    selectedPid === String(proc.pid)
                      ? "bg-sky-900/40 text-sky-300"
                      : "text-slate-300 hover:bg-ink-800"
                  }`}
                >
                  <input
                    type="radio"
                    name="arthas-pid"
                    checked={selectedPid === String(proc.pid)}
                    onChange={() => setSelectedPid(String(proc.pid))}
                    className="mt-0.5"
                  />
                  <span className="shrink-0">{proc.pid}</span>
                  <span className="min-w-0 break-all text-slate-400">{proc.command}</span>
                </label>
              ))}
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="flex flex-wrap gap-1">
              {ARTHAS_PRESETS.map((preset) => (
                <button
                  key={preset.label}
                  onClick={() => setCommand(preset.command)}
                  className="rounded border border-ink-600 px-2 py-0.5 text-[11px] text-slate-300 hover:bg-ink-800"
                >
                  {preset.label}
                </button>
              ))}
            </div>
            <textarea
              className={`${inputCls} h-16 resize-y font-mono`}
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              placeholder="Arthas 命令，多个用分号分隔；watch/trace 等请加 -n"
            />
            <input
              className={inputCls}
              value={jar}
              onChange={(e) => setJar(e.target.value)}
              placeholder="arthas-boot.jar 路径（可留空自动探测）"
            />
            <button onClick={runArthasCommand} disabled={busy} className={btnCls}>
              {busy ? "执行中…" : "执行（会弹窗确认）"}
            </button>
            <div className="text-[10px] text-slate-500">
              通过 arthas-boot.jar -c 批量执行；结果会输出到中间主会话（当前终端），执行前会弹窗确认。
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

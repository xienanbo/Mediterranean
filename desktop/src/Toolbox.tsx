import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatTerminalTranscript } from "./CodeBlock";

export interface Host {
  id: string;
  name: string;
  address: string;
  port: number;
  username: string;
  tags: string[];
}

type Tab = "overview" | "logs" | "files" | "arthas";

async function callModule<T>(
  hostRef: string,
  sessionId: string | null | undefined,
  name: string,
  params: Record<string, unknown> = {},
): Promise<T> {
  return invoke<T>("run_module", {
    hostRef,
    name,
    params,
    sessionId: sessionId ?? null,
  });
}

function joinPath(dir: string, name: string): string {
  if (dir === "/") return `/${name}`;
  return `${dir.replace(/\/+$/, "")}/${name}`;
}

function parentPath(path: string): string {
  if (path === "/" || path === "~" || path === "") return path || "/";
  const trimmed = path.replace(/\/+$/, "");
  const idx = trimmed.lastIndexOf("/");
  if (idx < 0) return path;
  if (idx === 0) return "/";
  const parent = trimmed.slice(0, idx);
  return parent === "" ? "/" : parent;
}

function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined) return "-";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 100 || unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

function formatKb(kb: number | null | undefined): string {
  if (kb === null || kb === undefined) return "-";
  return formatBytes(kb * 1024);
}

function formatUptime(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return "-";
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const mins = Math.floor((total % 3600) / 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${mins} 分`;
  return `${mins} 分`;
}

const inputCls =
  "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-xs outline-none focus:border-sky-500";
const btnCls =
  "rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500 disabled:opacity-50";
const btnGhostCls =
  "rounded border border-ink-600 px-2.5 py-1 text-xs text-slate-300 hover:bg-ink-800";

function ErrorBox({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div className="mt-2 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
      {message}
    </div>
  );
}

// ---------------------------------------------------------------------------
// 系统概览
// ---------------------------------------------------------------------------

interface Overview {
  hostname: string;
  kernel: string;
  uptime_seconds: number | null;
  loadavg: string;
  cpu_count: number | null;
  memory: {
    total_kb?: number;
    available_kb?: number;
    free_kb?: number;
    buffers_kb?: number;
    cached_kb?: number;
  };
  disks: {
    filesystem: string;
    size_kb: number | null;
    used_kb: number | null;
    available_kb: number | null;
    use_percent: string;
    mount: string;
  }[];
  top_processes: {
    user: string;
    pid: string;
    cpu_percent: string;
    mem_percent: string;
    command: string;
  }[];
  listening_ports: string[];
}

function OverviewPanel({
  host,
  sessionId,
}: {
  host: Host;
  sessionId?: string | null;
}) {
  const [data, setData] = useState<Overview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      setData(await callModule<Overview>(host.id, sessionId, "system-overview"));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }, [host.id, sessionId]);

  useEffect(() => {
    load();
  }, [load]);

  const memTotal = data?.memory.total_kb ?? null;
  const memAvail = data?.memory.available_kb ?? data?.memory.free_kb ?? null;
  const memUsed = memTotal !== null && memAvail !== null ? memTotal - memAvail : null;

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <span className="text-slate-400">主机系统概览（只读采集）</span>
        <button onClick={load} disabled={busy} className={btnCls}>
          {busy ? "采集中…" : "刷新"}
        </button>
      </div>
      <ErrorBox message={error} />
      {data && (
        <>
          <div className="grid grid-cols-2 gap-2">
            <InfoCell label="主机名" value={data.hostname || "-"} />
            <InfoCell label="内核" value={data.kernel || "-"} />
            <InfoCell label="运行时间" value={formatUptime(data.uptime_seconds)} />
            <InfoCell label="CPU 核数" value={data.cpu_count !== null ? String(data.cpu_count) : "-"} />
            <InfoCell label="负载" value={data.loadavg || "-"} />
            <InfoCell
              label="内存"
              value={
                memTotal !== null
                  ? `${formatKb(memUsed)} / ${formatKb(memTotal)}`
                  : "-"
              }
            />
          </div>

          <Section title="磁盘">
            <table className="w-full table-fixed text-[11px]">
              <thead className="text-slate-500">
                <tr>
                  <th className="w-24 text-left font-normal">挂载点</th>
                  <th className="w-14 text-right font-normal">已用</th>
                  <th className="w-16 text-right font-normal">总量</th>
                  <th className="w-12 text-right font-normal">使用率</th>
                  <th className="text-left font-normal">设备</th>
                </tr>
              </thead>
              <tbody>
                {data.disks.map((disk, index) => (
                  <tr key={`${disk.mount}-${index}`} className="border-t border-ink-800">
                    <td className="truncate py-1 pr-1 text-slate-300" title={disk.mount}>
                      {disk.mount}
                    </td>
                    <td className="py-1 text-right text-slate-400">{formatKb(disk.used_kb)}</td>
                    <td className="py-1 text-right text-slate-400">{formatKb(disk.size_kb)}</td>
                    <td className="py-1 text-right text-slate-400">{disk.use_percent}</td>
                    <td className="truncate py-1 pl-1 text-slate-500" title={disk.filesystem}>
                      {disk.filesystem}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Section>

          <Section title="CPU 占用前 10 进程">
            <table className="w-full text-[11px]">
              <thead className="text-slate-500">
                <tr>
                  <th className="w-12 text-left font-normal">PID</th>
                  <th className="w-12 text-right font-normal">CPU%</th>
                  <th className="w-12 text-right font-normal">MEM%</th>
                  <th className="text-left font-normal">命令</th>
                </tr>
              </thead>
              <tbody>
                {data.top_processes.map((proc, index) => (
                  <tr key={`${proc.pid}-${index}`} className="border-t border-ink-800">
                    <td className="py-1 text-slate-400">{proc.pid}</td>
                    <td className="py-1 text-right text-slate-400">{proc.cpu_percent}</td>
                    <td className="py-1 text-right text-slate-400">{proc.mem_percent}</td>
                    <td
                      className="truncate py-1 pl-1 font-mono text-slate-300"
                      title={`${proc.user}: ${proc.command}`}
                    >
                      {proc.command}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </Section>

          <Section title={`监听端口（${data.listening_ports.length}）`}>
            <pre className="max-h-40 overflow-auto whitespace-pre rounded bg-ink-950 p-2 font-mono text-[10px] text-slate-400">
              {data.listening_ports.length > 0
                ? data.listening_ports.join("\n")
                : "未发现监听端口"}
            </pre>
          </Section>
        </>
      )}
    </div>
  );
}

function InfoCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded border border-ink-700 bg-ink-950 px-2 py-1.5">
      <div className="text-[10px] text-slate-500">{label}</div>
      <div className="truncate text-slate-200" title={value}>
        {value}
      </div>
    </div>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="rounded border border-ink-700 bg-ink-950 p-2">
      <div className="mb-1 text-[11px] font-medium text-slate-400">{title}</div>
      {children}
    </div>
  );
}

// ---------------------------------------------------------------------------
// 日志查看
// ---------------------------------------------------------------------------

interface FileEntry {
  name: string;
  kind: "dir" | "file" | "link" | "other";
  size_bytes: number | null;
  modified_epoch: number | null;
}

interface LogResult {
  path: string;
  requested_lines: number;
  keyword: string | null;
  line_count: number;
  lines: string[];
}

function LogsPanel({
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

// ---------------------------------------------------------------------------
// 文件浏览 / 下载
// ---------------------------------------------------------------------------

function FilesPanel({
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

// ---------------------------------------------------------------------------
// Arthas 助手
// ---------------------------------------------------------------------------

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

function ArthasPanel({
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

// ---------------------------------------------------------------------------
// Toolbox container
// ---------------------------------------------------------------------------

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

import { useCallback, useEffect, useState } from "react";
import { btnCls } from "../lib/ui";
import type { Host } from "../workspace/types";
import {
  callModule,
  ErrorBox,
  formatKb,
  formatUptime,
  InfoCell,
  Section,
} from "./common";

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

export default function OverviewPanel({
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

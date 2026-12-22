import { formatBps } from "../lib/format";
import type { TopologyTraffic } from "./types";

// ---------------------------------------------------------------------------
// Small UI building blocks
// ---------------------------------------------------------------------------

export function StatusDot({ ok }: { ok: boolean }) {
  return (
    <span
      className={`inline-block h-1.5 w-1.5 shrink-0 rounded-full ${
        ok ? "bg-emerald-400" : "bg-rose-400"
      }`}
    />
  );
}

export function Badge({
  children,
  color = "slate",
  title,
}: {
  children: React.ReactNode;
  color?: "slate" | "sky" | "emerald" | "amber" | "rose" | "violet" | "teal";
  title?: string;
}) {
  const classes: Record<string, string> = {
    slate: "border-ink-600 bg-ink-800 text-slate-300",
    sky: "border-sky-800 bg-sky-950/60 text-sky-300",
    emerald: "border-emerald-800 bg-emerald-950/50 text-emerald-300",
    amber: "border-amber-800 bg-amber-950/50 text-amber-300",
    rose: "border-rose-800 bg-rose-950/50 text-rose-300",
    violet: "border-violet-800 bg-violet-950/50 text-violet-300",
    teal: "border-teal-800 bg-teal-950/50 text-teal-300",
  };
  return (
    <span
      title={title}
      className={`inline-flex shrink-0 items-center gap-1 rounded border px-1.5 py-0.5 text-[9px] leading-none ${classes[color]}`}
    >
      {children}
    </span>
  );
}

export function MiniMeter({
  label,
  value,
  suffix = "%",
}: {
  label: string;
  value: number | null;
  suffix?: string;
}) {
  const pct = value === null ? 0 : Math.max(0, Math.min(100, value));
  const color =
    pct >= 85 ? "#fb7185" : pct >= 65 ? "#fbbf24" : "#38bdf8";
  return (
    <div className="min-w-0 flex-1">
      <div className="flex items-center justify-between text-[9px] text-slate-500">
        <span>{label}</span>
        <span className="font-mono text-slate-300">
          {value === null ? "—" : `${value.toFixed(0)}${suffix}`}
        </span>
      </div>
      <div className="mt-0.5 h-1 w-full overflow-hidden rounded-full bg-ink-700">
        <div
          className="h-full rounded-full"
          style={{ width: `${value === null ? 0 : pct}%`, backgroundColor: color }}
        />
      </div>
    </div>
  );
}

export function TrafficNumbers({ traffic }: { traffic: TopologyTraffic }) {
  return (
    <span className="font-mono">
      ↑{formatBps(traffic.out_bps)} · ↓{formatBps(traffic.in_bps)} · {traffic.connections}连接
    </span>
  );
}

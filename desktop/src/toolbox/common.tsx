import { invoke } from "@tauri-apps/api/core";

export async function callModule<T>(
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

export function joinPath(dir: string, name: string): string {
  if (dir === "/") return `/${name}`;
  return `${dir.replace(/\/+$/, "")}/${name}`;
}

export function parentPath(path: string): string {
  if (path === "/" || path === "~" || path === "") return path || "/";
  const trimmed = path.replace(/\/+$/, "");
  const idx = trimmed.lastIndexOf("/");
  if (idx < 0) return path;
  if (idx === 0) return "/";
  const parent = trimmed.slice(0, idx);
  return parent === "" ? "/" : parent;
}

export function formatBytes(bytes: number | null | undefined): string {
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

export function formatKb(kb: number | null | undefined): string {
  if (kb === null || kb === undefined) return "-";
  return formatBytes(kb * 1024);
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return "-";
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const mins = Math.floor((total % 3600) / 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${mins} 分`;
  return `${mins} 分`;
}

export function ErrorBox({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div className="mt-2 whitespace-pre-wrap break-all rounded border border-rose-800 bg-rose-950/40 p-2 text-rose-300">
      {message}
    </div>
  );
}

export function InfoCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded border border-ink-700 bg-ink-950 px-2 py-1.5">
      <div className="text-[10px] text-slate-500">{label}</div>
      <div className="truncate text-slate-200" title={value}>
        {value}
      </div>
    </div>
  );
}

export function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="rounded border border-ink-700 bg-ink-950 p-2">
      <div className="mb-1 text-[11px] font-medium text-slate-400">{title}</div>
      {children}
    </div>
  );
}

export interface FileEntry {
  name: string;
  kind: "dir" | "file" | "link" | "other";
  size_bytes: number | null;
  modified_epoch: number | null;
}

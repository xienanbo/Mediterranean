/** Shared display formatters used across views. */

export function truncate(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

export function formatBps(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return "-";
  if (value < 1024) return `${value.toFixed(0)} B/s`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB/s`;
  return `${(value / 1024 / 1024).toFixed(2)} MB/s`;
}

export function formatKb(kb: number | null | undefined): string {
  if (kb === null || kb === undefined) return "-";
  const bytes = kb * 1024;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} GB`;
  return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} TB`;
}

export function formatTime(value: string | number): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return String(value);
  return date.toLocaleString();
}

export function displayNamespace(ns: string): string {
  return ns && ns.trim() ? ns : "public";
}

export function maskAccessKeyId(ak: string): string {
  if (ak.length <= 8) return ak;
  return `${ak.slice(0, 4)}****${ak.slice(-4)}`;
}

export function parseRegions(raw: string): string[] {
  return raw
    .split(",")
    .map((region) => region.trim())
    .filter(Boolean);
}

export function parseTags(raw: string): string[] {
  return raw
    .split(",")
    .map((tag) => tag.trim())
    .filter(Boolean);
}

import type { MessageLevel } from "./types";

export function defaultAutoDismiss(level: MessageLevel, _interactive: boolean): number {
  switch (level) {
    case "success":
      return 4500;
    case "warning":
      return 9000;
    case "error":
      return 0;
    default:
      return 5000;
  }
}

export const LEVEL_META: Record<
  MessageLevel,
  { label: string; icon: string; border: string; bg: string; text: string; badge: string }
> = {
  info: {
    label: "提示",
    icon: "i",
    border: "border-sky-700/70",
    bg: "bg-sky-950/75",
    text: "text-sky-300",
    badge: "bg-sky-900/60 text-sky-200",
  },
  success: {
    label: "成功",
    icon: "✓",
    border: "border-emerald-700/70",
    bg: "bg-emerald-950/75",
    text: "text-emerald-300",
    badge: "bg-emerald-900/60 text-emerald-200",
  },
  warning: {
    label: "警告",
    icon: "!",
    border: "border-amber-700/70",
    bg: "bg-amber-950/75",
    text: "text-amber-300",
    badge: "bg-amber-900/60 text-amber-200",
  },
  error: {
    label: "错误",
    icon: "✕",
    border: "border-rose-700/70",
    bg: "bg-rose-950/75",
    text: "text-rose-300",
    badge: "bg-rose-900/60 text-rose-200",
  },
};

import type { ReactNode } from "react";

export const cardCls = "rounded-lg border border-ink-700 bg-ink-900 p-3";
export const cardShellCls = "rounded-lg border border-ink-700 bg-ink-900/60";

export function Card({ className = "", children }: { className?: string; children: ReactNode }) {
  return <div className={`${cardCls} ${className}`}>{children}</div>;
}

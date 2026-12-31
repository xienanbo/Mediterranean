import type { ReactNode } from "react";

/**
 * Scroll wrapper for flex layouts. Native scrollbars are hidden globally and
 * replaced by `GlobalOverlayScrollbar`, so this only provides the scroll box.
 */
export default function OverlayScroll({
  className = "",
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return <div className={`min-h-0 min-w-0 flex-1 overflow-y-auto ${className}`}>{children}</div>;
}

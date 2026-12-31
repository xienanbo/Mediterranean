import { useEffect } from "react";
import { setUiContext } from "../api/approvals";

/**
 * Report the active page + focus/hidden state so the backend scheduler can
 * adjust refresh intervals (foreground fast, background slow, hidden paused).
 */
export function useUiContext(activePageId: string): void {
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const sync = () => {
      void setUiContext({
        page: activePageId,
        focused: document.hasFocus(),
        hidden: document.visibilityState === "hidden",
      }).catch(() => {});
    };
    sync();
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    document.addEventListener("visibilitychange", sync);
    return () => {
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [activePageId]);
}

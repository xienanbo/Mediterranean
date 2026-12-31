import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { GitLabSyncProgress } from "../api/types";

/** Show GitLab sync progress emitted by the backend gitlab.sync task. */
export function useGitLabProgress() {
  const [progress, setProgress] = useState<GitLabSyncProgress | null>(null);

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const unlisten = listen<GitLabSyncProgress>("gitlab://sync-progress", (event) => {
      const message = event.payload;
      setProgress(message);
      if (message.phase === "done") {
        window.setTimeout(() => {
          setProgress((current) =>
            current && current.account_id === message.account_id && current.phase === "done"
              ? null
              : current,
          );
        }, 2500);
      }
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const clear = useCallback(() => setProgress(null), []);
  return { progress, clear };
}

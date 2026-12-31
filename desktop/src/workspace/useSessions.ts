import { useCallback, useRef, useState } from "react";
import type { Host } from "./types";

export interface SessionTab {
  id: string;
  host: Host;
}

function createTabId(): string {
  try {
    return crypto.randomUUID();
  } catch {
    return `tab-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  }
}

/** Terminal session tabs, active tab, and SSH session-id bookkeeping. */
export function useSessions() {
  const [tabs, setTabs] = useState<SessionTab[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [sessionIds, setSessionIds] = useState<Record<string, string | null>>({});
  const terminalWriters = useRef<Record<string, (data: string) => void>>({});

  const writeToTerminal = useCallback((tabId: string, text: string) => {
    const writer = terminalWriters.current[tabId];
    if (writer) {
      writer(text);
      return true;
    }
    return false;
  }, []);

  const createSession = useCallback((host: Host) => {
    const id = createTabId();
    setTabs((prev) => [...prev, { id, host }]);
    setActiveId(id);
  }, []);

  const openHost = useCallback(
    (host: Host) => {
      const existing = tabs.find((tab) => tab.host.id === host.id);
      if (existing) {
        setActiveId(existing.id);
      } else {
        createSession(host);
      }
    },
    [tabs, createSession],
  );

  const closeTab = useCallback((tabId: string) => {
    setTabs((prev) => {
      const index = prev.findIndex((t) => t.id === tabId);
      if (index < 0) return prev;
      const remaining = prev.filter((t) => t.id !== tabId);
      setActiveId((current) => {
        if (current !== tabId) return current;
        if (remaining.length === 0) return null;
        const next = remaining[Math.min(index, remaining.length - 1)];
        return next.id;
      });
      return remaining;
    });
    setSessionIds((prev) => {
      if (!(tabId in prev)) return prev;
      const next = { ...prev };
      delete next[tabId];
      return next;
    });
  }, []);

  const updateHostInTabs = useCallback((updated: Host) => {
    setTabs((prev) =>
      prev.map((tab) => (tab.host.id === updated.id ? { ...tab, host: updated } : tab)),
    );
  }, []);

  const updateHostsInTabs = useCallback((updated: Host[]) => {
    const byId = new Map(updated.map((host) => [host.id, host]));
    setTabs((prev) =>
      prev.map((tab) => {
        const next = byId.get(tab.host.id);
        return next ? { ...tab, host: next } : tab;
      }),
    );
  }, []);

  const removeHostTabs = useCallback(
    (hostId: string) => {
      setTabs((prev) => {
        const removedIndex = prev.findIndex((t) => t.host.id === hostId);
        const remaining = prev.filter((t) => t.host.id !== hostId);
        setActiveId((current) => {
          const currentTab = prev.find((t) => t.id === current);
          if (currentTab?.host.id !== hostId) return current;
          if (remaining.length === 0) return null;
          const next = remaining[Math.min(Math.max(removedIndex, 0), remaining.length - 1)];
          return next.id;
        });
        return remaining;
      });
      setSessionIds((prev) => {
        const next: Record<string, string | null> = {};
        for (const tab of tabs) {
          if (tab.host.id !== hostId && tab.id in prev) next[tab.id] = prev[tab.id];
        }
        return next;
      });
    },
    [tabs],
  );

  return {
    tabs,
    activeId,
    setActiveId,
    sessionIds,
    setSessionIds,
    terminalWriters,
    writeToTerminal,
    createSession,
    openHost,
    closeTab,
    updateHostInTabs,
    updateHostsInTabs,
    removeHostTabs,
  };
}

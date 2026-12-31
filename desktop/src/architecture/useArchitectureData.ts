import { useCallback, useEffect, useRef, useState } from "react";
import { getArchitectureGraph, getArchitectureRuntime } from "../api/architecture";
import { toErrorMessage } from "../api/errors";
import { listRegistryConfigs } from "../api/registry";
import { useDataChanged, useResourceChanged } from "../hooks/useDataChanged";
import { triggerTask } from "../lib/scheduler";
import { truncate } from "../lib/format";
import type { NotifyInput } from "../MessageCenter";
import type { ArchitectureRuntime, RegistryConfig, TopologyGraph } from "./types";

type Notify = (input: NotifyInput) => string | null;

/** Data loading + runtime refresh orchestration for the architecture view. */
export function useArchitectureData(notify: Notify) {
  const [graph, setGraph] = useState<TopologyGraph | null>(null);
  const [configs, setConfigs] = useState<RegistryConfig[]>([]);
  const [runtime, setRuntime] = useState<ArchitectureRuntime | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [runtimeBusy, setRuntimeBusy] = useState(false);
  const refreshRuntimeRef = useRef<() => void>(() => {});

  // Read the latest runtime snapshot from the backend cache (no remote work).
  const loadRuntime = useCallback(async () => {
    try {
      const data = await getArchitectureRuntime();
      setRuntime(data);
      if (data.warnings.length > 0) {
        notify({
          key: "architecture-runtime-warnings",
          level: "warning",
          title: "架构运行时采集提示",
          summary: `${data.warnings.length} 条提示：${truncate(data.warnings[0], 80)}`,
          content: data.warnings.map((warning, index) => `${index + 1}. ${warning}`).join("\n"),
          page: "架构",
          pageId: "architecture",
          actions: [
            {
              id: "retry-runtime",
              label: "重新采集",
              tone: "primary",
              onClick: () => {
                refreshRuntimeRef.current();
              },
            },
          ],
        });
      }
    } catch (err) {
      const message = toErrorMessage(err);
      notify({
        key: "architecture-runtime-error",
        level: "error",
        title: "实时指标/流量采集失败",
        summary: truncate(message, 90),
        content: message,
        page: "架构",
        pageId: "architecture",
        actions: [
          {
            id: "retry-runtime",
            label: "重试采集",
            tone: "primary",
            onClick: () => {
              refreshRuntimeRef.current();
            },
          },
        ],
      });
    }
  }, [notify]);

  // Trigger the backend architecture.runtime task and reload the fresh cache.
  const refreshRuntime = useCallback(async () => {
    setRuntimeBusy(true);
    try {
      await triggerTask("architecture.runtime", null, true);
      await loadRuntime();
    } catch (err) {
      const message = toErrorMessage(err);
      notify({
        key: "architecture-runtime-error",
        level: "error",
        title: "实时指标/流量采集失败",
        summary: truncate(message, 90),
        content: message,
        page: "架构",
        pageId: "architecture",
        actions: [
          {
            id: "retry-runtime",
            label: "重试采集",
            tone: "primary",
            onClick: () => {
              refreshRuntimeRef.current();
            },
          },
        ],
      });
    } finally {
      setRuntimeBusy(false);
    }
  }, [loadRuntime, notify]);

  useEffect(() => {
    refreshRuntimeRef.current = () => {
      void refreshRuntime();
    };
  }, [refreshRuntime]);

  const loadGraph = useCallback(async () => {
    setError(null);
    try {
      const data = await getArchitectureGraph();
      setGraph(data);
      void listRegistryConfigs(null, null)
        .then(setConfigs)
        .catch(() => {});
    } catch (err) {
      setError(toErrorMessage(err));
    }
  }, []);

  const loadAll = useCallback(async () => {
    setBusy(true);
    try {
      await loadGraph();
      await refreshRuntime();
    } finally {
      setBusy(false);
    }
  }, [loadGraph, refreshRuntime]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      await loadGraph();
      if (!cancelled) await loadRuntime();
    })();
    return () => {
      cancelled = true;
    };
  }, [loadGraph, loadRuntime]);

  // Backend scheduler tasks emit invalidation events after refreshing data.
  useDataChanged(["architecture.runtime"], () => {
    void loadRuntime();
  });
  useDataChanged(["cloud.assets", "registry"], () => {
    void loadGraph();
  });
  useResourceChanged(() => {
    void loadGraph();
  });

  return {
    graph,
    configs,
    runtime,
    error,
    busy,
    runtimeBusy,
    refreshRuntime,
    loadGraph,
    loadAll,
  };
}

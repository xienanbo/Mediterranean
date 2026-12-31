import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface DataChangedEvent {
  domain: string;
  args?: Record<string, unknown> | null;
}

export interface TaskStateEvent {
  state: "started" | "finished";
  task_id: string;
  at: number;
  triggered_by: string;
  ok?: boolean;
  error?: string | null;
}

export interface TaskStatusSnapshot {
  id: string;
  title: string;
  running: boolean;
  paused: boolean;
  last_started_ms?: number | null;
  last_finished_ms?: number | null;
  last_ok_ms?: number | null;
  last_error?: string | null;
  next_due_ms?: number | null;
  effective_interval_secs?: number | null;
  run_count: number;
  skipped_count: number;
  failure_count: number;
}

/** Trigger a backend task. With wait=true resolves with the task result
 * (coalescing with any run already in flight). */
export async function triggerTask<T = unknown>(
  taskId: string,
  args?: Record<string, unknown> | null,
  wait = true,
): Promise<T> {
  return invoke<T>("trigger_task", { taskId, args: args ?? null, wait });
}

/** Subscribe to backend data invalidation events for the given domains. */
export function onDataChanged(
  domains: string[] | "*",
  handler: (event: DataChangedEvent) => void,
): () => void {
  let unlisten: UnlistenFn | undefined;
  let disposed = false;
  void listen<DataChangedEvent>("data://changed", (event) => {
    if (disposed) return;
    const payload = event.payload;
    if (domains === "*" || domains.includes(payload.domain)) {
      handler(payload);
    }
  }).then((fn) => {
    if (disposed) {
      fn();
    } else {
      unlisten = fn;
    }
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

/** Subscribe to scheduler task state transitions. */
export function onTaskState(
  taskId: string | "*",
  handler: (event: TaskStateEvent) => void,
): () => void {
  let unlisten: UnlistenFn | undefined;
  let disposed = false;
  void listen<TaskStateEvent>("scheduler://task-state", (event) => {
    if (disposed) return;
    if (taskId === "*" || event.payload.task_id === taskId) {
      handler(event.payload);
    }
  }).then((fn) => {
    if (disposed) {
      fn();
    } else {
      unlisten = fn;
    }
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

export async function schedulerStatus(): Promise<TaskStatusSnapshot[]> {
  return invoke<TaskStatusSnapshot[]>("scheduler_status");
}

import { invoke } from "@tauri-apps/api/core";

export interface OpenShellParams {
  hostId: string;
  cols: number;
  rows: number;
  onEvent: unknown;
}

export function openShell(params: OpenShellParams): Promise<string> {
  return invoke<string>("open_shell", { ...params });
}

export function writeSession(sessionId: string, data: string): Promise<void> {
  return invoke("write_session", { sessionId, data });
}

export function resizeSession(sessionId: string, cols: number, rows: number): Promise<void> {
  return invoke("resize_session", { sessionId, cols, rows });
}

export function closeSession(sessionId: string): Promise<void> {
  return invoke("close_session", { sessionId });
}

export function runModule<T>(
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

/** Normalize errors thrown by Tauri IPC (usually strings) or JS code. */
export function toErrorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  try {
    return String(err);
  } catch {
    return "未知错误";
  }
}

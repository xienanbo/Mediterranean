import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

import { schedulerStatus, triggerTask } from "./scheduler";

describe("lib/scheduler", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("triggerTask passes taskId, args (default null) and wait flag", async () => {
    invokeMock.mockResolvedValueOnce({ results: [] });
    const result = await triggerTask("cloud.assets", { accountId: "a1" });
    expect(invokeMock).toHaveBeenCalledWith("trigger_task", {
      taskId: "cloud.assets",
      args: { accountId: "a1" },
      wait: true,
    });
    expect(result).toEqual({ results: [] });
  });

  it("triggerTask supports background (wait=false) triggers without args", async () => {
    await triggerTask("gitlab.sync", null, false);
    expect(invokeMock).toHaveBeenCalledWith("trigger_task", {
      taskId: "gitlab.sync",
      args: null,
      wait: false,
    });
  });

  it("schedulerStatus invokes scheduler_status", async () => {
    invokeMock.mockResolvedValueOnce([]);
    await schedulerStatus();
    expect(invokeMock).toHaveBeenCalledWith("scheduler_status");
  });
});

import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { listPendingApprovals, respondApproval as respondApprovalApi } from "../api/approvals";
import { toErrorMessage } from "../api/errors";
import type { ApprovalRequest } from "../api/types";
import type { NotifyInput } from "../MessageCenter";

/** Pending CLI/AI approval queue fed by the backend approval.poll task. */
export function useApprovals(
  notify: (input: NotifyInput) => string | null,
  reportError: (title: string, err: unknown) => void,
) {
  const [pendingApprovals, setPendingApprovals] = useState<ApprovalRequest[]>([]);
  const [focusedApprovalId, setFocusedApprovalId] = useState<string | null>(null);
  const [approvalBusy, setApprovalBusy] = useState(false);

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const refresh = async () => {
      try {
        setPendingApprovals(await listPendingApprovals());
      } catch {
        /* ignore transient errors */
      }
    };
    void refresh();
    const unlisten = listen("approval://refresh", () => void refresh());
    const unlistenFocus = listen<{ id?: string }>("approval://focus", (event) => {
      setFocusedApprovalId(event.payload?.id ?? null);
      void refresh();
    });
    return () => {
      unlisten.then((fn) => fn());
      unlistenFocus.then((fn) => fn());
    };
  }, []);

  const respondApproval = useCallback(
    async (approval: ApprovalRequest, approved: boolean) => {
      setApprovalBusy(true);
      try {
        await respondApprovalApi(approval.id, approved);
        setPendingApprovals((prev) => prev.filter((item) => item.id !== approval.id));
      } catch (err) {
        try {
          const list = await listPendingApprovals();
          setPendingApprovals(list);
          if (!list.some((item) => item.id === approval.id)) {
            notify({
              level: "info",
              title: "审批已处理",
              summary: "该审批请求已由其他窗口处理或已过期。",
              content: "该审批请求已由其他窗口处理或已过期。",
              page: "工作台",
              pageId: "workspace",
              key: `approval-handled-${approval.id}`,
            });
            return;
          }
        } catch {
          /* fall through to report the original error */
        }
        reportError(approved ? "批准请求失败" : "拒绝请求失败", toErrorMessage(err));
      } finally {
        setApprovalBusy(false);
      }
    },
    [notify, reportError],
  );

  const activeApproval =
    pendingApprovals.find((item) => item.id === focusedApprovalId) ?? pendingApprovals[0];

  return {
    pendingApprovals,
    activeApproval,
    approvalBusy,
    respondApproval,
  };
}

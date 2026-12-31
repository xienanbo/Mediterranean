import { invoke } from "@tauri-apps/api/core";
import type { ActivityRecord, ApprovalRequest } from "./types";

export function listPendingApprovals(): Promise<ApprovalRequest[]> {
  return invoke<ApprovalRequest[]>("list_pending_approvals");
}

export function respondApproval(id: string, approved: boolean): Promise<ApprovalRequest> {
  return invoke<ApprovalRequest>("respond_approval", { id, approved });
}

export function respondPrompt(id: string, approved: boolean): Promise<void> {
  return invoke("respond_prompt", { id, approved });
}

export function listActivity(limit = 200): Promise<ActivityRecord[]> {
  return invoke<ActivityRecord[]>("list_activity", { limit });
}

export function setUiContext(context: {
  page: string;
  focused: boolean;
  hidden: boolean;
}): Promise<void> {
  return invoke("set_ui_context", { ...context });
}

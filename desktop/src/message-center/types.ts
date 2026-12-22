/**
 * Global message center module.
 *
 * Pages emit messages through `useMessageCenter().notify(...)` and must follow
 * the AppMessage/NotifyInput shape defined here:
 * - level: info | success | warning | error
 * - page/pageId: where the message came from (page badge can navigate back)
 * - pure notification when `actions` is omitted, interactive when provided
 * - `key` enables in-place updates (dedupe) and "本次使用不再提示" session mute
 * - `summary` is shown in the popup bubble, `content` is the full body
 */

export type MessageLevel = "info" | "success" | "warning" | "error";

export interface MessageAction {
  id?: string;
  label: string;
  tone?: "default" | "primary" | "danger";
  onClick: () => void | Promise<void>;
  /** Remove the message from the center after the action completes. */
  dismiss?: boolean;
}

export interface AppMessage {
  id: string;
  key?: string;
  level: MessageLevel;
  title: string;
  summary: string;
  content: string;
  page: string;
  pageId?: string;
  createdAt: number;
  read: boolean;
  actions?: MessageAction[];
  muteable?: boolean;
}

export interface NotifyInput {
  key?: string;
  level?: MessageLevel;
  title: string;
  summary?: string;
  content?: string;
  page: string;
  pageId?: string;
  actions?: MessageAction[];
  muteable?: boolean;
  /** Force bubble behavior; default follows level (errors/interactive stay). */
  autoDismissMs?: number;
  toast?: boolean;
}

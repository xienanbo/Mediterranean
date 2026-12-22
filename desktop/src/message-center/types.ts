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
 * - messages are persisted in SQLite (`messages` table); historical messages
 *   keep their action labels as inert `staleActions` after an app restart
 */

export type MessageLevel = "info" | "success" | "warning" | "error";

export type MessageActionTone = "default" | "primary" | "danger";

export type MessageFilter = "all" | "unread" | "interactive";

/** Serializable action metadata (persisted with the message). */
export interface MessageActionMeta {
  id?: string;
  label: string;
  tone?: MessageActionTone;
  dismiss?: boolean;
}

export interface MessageAction extends MessageActionMeta {
  onClick: () => void | Promise<void>;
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
  /** Action labels restored from persistence; shown disabled after restart. */
  staleActions?: MessageActionMeta[];
  /** True when the message was created as interactive (persisted flag). */
  interactive?: boolean;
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

export interface MessageCounts {
  total: number;
  unread: number;
  interactive: number;
}

export function isInteractiveMessage(message: AppMessage): boolean {
  return (
    (message.actions?.length ?? 0) > 0 ||
    (message.staleActions?.length ?? 0) > 0 ||
    message.interactive === true
  );
}

export function actionMeta(action: MessageAction): MessageActionMeta {
  return {
    id: action.id,
    label: action.label,
    tone: action.tone,
    dismiss: action.dismiss,
  };
}

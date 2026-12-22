/**
 * Message center persistence bridge.
 *
 * In the Tauri desktop shell messages are persisted in SQLite through IPC
 * (`list_messages` / `save_message` / ...). When running outside Tauri (plain
 * Vite browser preview) the same contract is emulated in memory so the message
 * center keeps working during frontend development.
 */
import { invoke } from "@tauri-apps/api/core";
import type {
  AppMessage,
  MessageActionMeta,
  MessageCounts,
  MessageFilter,
  MessageLevel,
} from "./types";

export const DEFAULT_PAGE_SIZE = 20;
export const PAGE_SIZE_OPTIONS = [10, 20, 50] as const;

export interface MessagePage {
  items: AppMessage[];
  total: number;
  page: number;
  pageSize: number;
  counts: MessageCounts;
}

export interface PersistMessageInput {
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
  muteable: boolean;
  interactive: boolean;
  actions: MessageActionMeta[];
}

interface RawMessage {
  id: string;
  key?: string | null;
  level: MessageLevel;
  title: string;
  summary: string;
  content: string;
  page: string;
  page_id?: string | null;
  created_at: number;
  read: boolean;
  muteable: boolean;
  interactive: boolean;
  actions?: Array<{
    id?: string | null;
    label: string;
    tone?: string | null;
    dismiss?: boolean | null;
  }>;
}

interface RawMessagePage {
  items: RawMessage[];
  total: number;
  page: number;
  page_size: number;
  counts: MessageCounts;
}

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function normalizeTone(tone?: string | null): MessageActionMeta["tone"] {
  return tone === "primary" || tone === "danger" ? tone : "default";
}

function toAppMessage(raw: RawMessage): AppMessage {
  const staleActions: MessageActionMeta[] = (raw.actions ?? []).map((action) => ({
    id: action.id ?? undefined,
    label: action.label,
    tone: normalizeTone(action.tone),
    dismiss: action.dismiss ?? false,
  }));
  return {
    id: raw.id,
    key: raw.key ?? undefined,
    level: raw.level,
    title: raw.title,
    summary: raw.summary,
    content: raw.content,
    page: raw.page,
    pageId: raw.page_id ?? undefined,
    createdAt: raw.created_at,
    read: raw.read,
    muteable: raw.muteable,
    interactive: raw.interactive || staleActions.length > 0,
    staleActions: staleActions.length > 0 ? staleActions : undefined,
  };
}

function toRawMessage(input: PersistMessageInput): RawMessage {
  return {
    id: input.id,
    key: input.key ?? null,
    level: input.level,
    title: input.title,
    summary: input.summary,
    content: input.content,
    page: input.page,
    page_id: input.pageId ?? null,
    created_at: input.createdAt,
    read: input.read,
    muteable: input.muteable,
    interactive: input.interactive,
    actions: input.actions.map((action) => ({
      id: action.id ?? null,
      label: action.label,
      tone: action.tone ?? "default",
      dismiss: action.dismiss ?? false,
    })),
  };
}

// ---------------------------------------------------------------------------
// In-memory fallback (non-Tauri preview only)
// ---------------------------------------------------------------------------

const memoryStore = new Map<string, RawMessage>();

function memoryMatches(raw: RawMessage, filter: MessageFilter): boolean {
  if (filter === "unread") return !raw.read;
  if (filter === "interactive") return raw.interactive;
  return true;
}

function memorySorted(): RawMessage[] {
  return Array.from(memoryStore.values()).sort((a, b) => b.created_at - a.created_at);
}

function memoryCounts(): MessageCounts {
  const all = Array.from(memoryStore.values());
  return {
    total: all.length,
    unread: all.filter((item) => !item.read).length,
    interactive: all.filter((item) => item.interactive).length,
  };
}

// ---------------------------------------------------------------------------
// Public contract
// ---------------------------------------------------------------------------

export async function fetchMessages(
  filter: MessageFilter,
  page: number,
  pageSize: number,
): Promise<MessagePage> {
  if (inTauri()) {
    const raw = await invoke<RawMessagePage>("list_messages", {
      filter,
      page,
      pageSize,
    });
    return {
      items: raw.items.map(toAppMessage),
      total: raw.total,
      page: raw.page,
      pageSize: raw.page_size,
      counts: raw.counts,
    };
  }
  const filtered = memorySorted().filter((item) => memoryMatches(item, filter));
  const total = filtered.length;
  const totalPages = Math.max(1, Math.ceil(total / pageSize));
  const effectivePage = Math.min(Math.max(1, page), totalPages);
  const start = (effectivePage - 1) * pageSize;
  return {
    items: filtered.slice(start, start + pageSize).map(toAppMessage),
    total,
    page: effectivePage,
    pageSize,
    counts: memoryCounts(),
  };
}

export async function persistMessage(input: PersistMessageInput): Promise<void> {
  if (inTauri()) {
    await invoke("save_message", { message: toRawMessage(input) });
    return;
  }
  memoryStore.set(input.id, toRawMessage(input));
}

export async function setMessageRead(id: string, read: boolean): Promise<void> {
  if (inTauri()) {
    await invoke("set_message_read", { id, read });
    return;
  }
  const existing = memoryStore.get(id);
  if (existing) existing.read = read;
}

export async function markAllMessagesRead(): Promise<void> {
  if (inTauri()) {
    await invoke("mark_all_messages_read");
    return;
  }
  for (const item of memoryStore.values()) item.read = true;
}

export async function markMessagesByKeyRead(key: string): Promise<void> {
  if (inTauri()) {
    await invoke("mark_messages_by_key_read", { key });
    return;
  }
  for (const item of memoryStore.values()) {
    if (item.key === key) item.read = true;
  }
}

export async function deleteMessage(id: string): Promise<void> {
  if (inTauri()) {
    await invoke("delete_message", { id });
    return;
  }
  memoryStore.delete(id);
}

export async function clearReadMessages(): Promise<void> {
  if (inTauri()) {
    await invoke("clear_read_messages");
    return;
  }
  for (const [id, item] of memoryStore.entries()) {
    if (item.read) memoryStore.delete(id);
  }
}

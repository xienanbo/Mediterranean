import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { truncate } from "../lib/format";
import { defaultAutoDismiss, LEVEL_META } from "./constants";
import type { AppMessage, MessageAction, NotifyInput } from "./types";

interface MessageCenterContextValue {
  messages: AppMessage[];
  toasts: AppMessage[];
  unreadCount: number;
  open: boolean;
  focusedId: string | null;
  setOpen: (value: boolean) => void;
  focusMessage: (id: string | null) => void;
  notify: (input: NotifyInput) => string | null;
  markRead: (id: string, read?: boolean) => void;
  markAllRead: () => void;
  removeMessage: (id: string) => void;
  clearRead: () => void;
  muteKey: (key: string) => void;
  isMuted: (key?: string) => boolean;
  dismissToast: (id: string) => void;
  openMessage: (id: string) => void;
  runAction: (message: AppMessage, action: MessageAction) => Promise<void>;
}

const MessageCenterContext = createContext<MessageCenterContextValue | null>(
  null,
);
const MessageNotifyContext = createContext<
  ((input: NotifyInput) => string | null) | null
>(null);

const MUTE_STORAGE_KEY = "mediterranean.messages.muted.session";

function loadMutedKeys(): Set<string> {
  try {
    const raw = window.sessionStorage.getItem(MUTE_STORAGE_KEY);
    if (!raw) return new Set();
    const parsed = JSON.parse(raw) as unknown;
    if (Array.isArray(parsed)) {
      return new Set(parsed.filter((item): item is string => typeof item === "string"));
    }
  } catch {
    /* ignore storage errors */
  }
  return new Set();
}

function saveMutedKeys(keys: Set<string>) {
  try {
    window.sessionStorage.setItem(
      MUTE_STORAGE_KEY,
      JSON.stringify(Array.from(keys)),
    );
  } catch {
    /* ignore storage errors */
  }
}

let messageSequence = 0;
function nextMessageId(): string {
  messageSequence += 1;
  return `msg-${Date.now()}-${messageSequence}`;
}

export function MessageCenterProvider({ children }: { children: React.ReactNode }) {
  const [messages, setMessages] = useState<AppMessage[]>([]);
  const messagesRef = useRef<AppMessage[]>([]);
  const [toasts, setToasts] = useState<AppMessage[]>([]);
  const [mutedKeys, setMutedKeys] = useState<Set<string>>(loadMutedKeys);
  const mutedRef = useRef(mutedKeys);
  const [open, setOpen] = useState(false);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const timersRef = useRef<Map<string, number>>(new Map());

  useEffect(() => {
    mutedRef.current = mutedKeys;
    saveMutedKeys(mutedKeys);
  }, [mutedKeys]);

  useEffect(
    () => () => {
      for (const timer of timersRef.current.values()) {
        window.clearTimeout(timer);
      }
      timersRef.current.clear();
    },
    [],
  );

  const commitMessages = useCallback(
    (updater: (prev: AppMessage[]) => AppMessage[]) => {
      const next = updater(messagesRef.current);
      messagesRef.current = next;
      setMessages(next);
    },
    [],
  );

  const dismissToast = useCallback((id: string) => {
    const timer = timersRef.current.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timersRef.current.delete(id);
    }
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const markRead = useCallback(
    (id: string, read = true) => {
      commitMessages((prev) =>
        prev.map((item) => (item.id === id ? { ...item, read } : item)),
      );
    },
    [commitMessages],
  );

  const removeMessage = useCallback(
    (id: string) => {
      commitMessages((prev) => prev.filter((item) => item.id !== id));
      dismissToast(id);
    },
    [commitMessages, dismissToast],
  );

  const markAllRead = useCallback(() => {
    commitMessages((prev) => prev.map((item) => ({ ...item, read: true })));
  }, [commitMessages]);

  const clearRead = useCallback(() => {
    commitMessages((prev) => prev.filter((item) => !item.read));
  }, [commitMessages]);

  const muteKey = useCallback(
    (key: string) => {
      setMutedKeys((prev) => {
        if (prev.has(key)) return prev;
        const next = new Set(prev);
        next.add(key);
        return next;
      });
      // Mark existing messages with this key as read and dismiss their bubbles.
      commitMessages((prev) =>
        prev.map((item) => (item.key === key ? { ...item, read: true } : item)),
      );
      setToasts((prev) => {
        for (const toast of prev) {
          if (toast.key === key) {
            const timer = timersRef.current.get(toast.id);
            if (timer !== undefined) {
              window.clearTimeout(timer);
              timersRef.current.delete(toast.id);
            }
          }
        }
        return prev.filter((item) => item.key !== key);
      });
    },
    [commitMessages],
  );

  const isMuted = useCallback(
    (key?: string) => (key ? mutedRef.current.has(key) : false),
    [],
  );

  const scheduleToastDismiss = useCallback(
    (message: AppMessage, input: NotifyInput) => {
      const existing = timersRef.current.get(message.id);
      if (existing !== undefined) {
        window.clearTimeout(existing);
        timersRef.current.delete(message.id);
      }
      const interactive = (input.actions?.length ?? 0) > 0;
      const delay =
        input.autoDismissMs !== undefined
          ? input.autoDismissMs
          : defaultAutoDismiss(message.level, interactive);
      if (delay > 0) {
        const timer = window.setTimeout(() => {
          timersRef.current.delete(message.id);
          setToasts((prev) => prev.filter((item) => item.id !== message.id));
        }, delay);
        timersRef.current.set(message.id, timer);
      }
    },
    [],
  );

  const notify = useCallback(
    (input: NotifyInput): string | null => {
      const key = input.key;
      if (key && mutedRef.current.has(key)) return null;
      const level = input.level ?? "info";
      const content = input.content ?? input.summary ?? input.title;
      const summary = input.summary ?? truncate(content, 96);
      const now = Date.now();
      const existingIndex = key
        ? messagesRef.current.findIndex((item) => item.key === key)
        : -1;
      let message: AppMessage;
      if (existingIndex >= 0) {
        const existing = messagesRef.current[existingIndex];
        message = {
          ...existing,
          level,
          title: input.title,
          summary,
          content,
          page: input.page,
          pageId: input.pageId ?? existing.pageId,
          createdAt: now,
          read: false,
          actions: input.actions,
          muteable: input.muteable ?? existing.muteable,
        };
        commitMessages((prev) =>
          prev.map((item, index) => (index === existingIndex ? message : item)),
        );
      } else {
        message = {
          id: nextMessageId(),
          key,
          level,
          title: input.title,
          summary,
          content,
          page: input.page,
          pageId: input.pageId,
          createdAt: now,
          read: false,
          actions: input.actions,
          muteable: input.muteable ?? true,
        };
        commitMessages((prev) => [message, ...prev]);
      }

      if (input.toast !== false) {
        setToasts((prev) => {
          const withoutSame = prev.filter((item) => item.id !== message.id);
          return [message, ...withoutSame].slice(0, 4);
        });
        scheduleToastDismiss(message, input);
      }
      return message.id;
    },
    [commitMessages, scheduleToastDismiss],
  );

  const runAction = useCallback(
    async (message: AppMessage, action: MessageAction) => {
      markRead(message.id, true);
      try {
        await action.onClick();
        if (action.dismiss) removeMessage(message.id);
      } catch (err) {
        notify({
          level: "error",
          title: "消息操作失败",
          summary: `${message.title}：${action.label}`,
          content: String(err),
          page: message.page,
          pageId: message.pageId,
        });
      }
    },
    [markRead, removeMessage, notify],
  );

  const openMessage = useCallback(
    (id: string) => {
      markRead(id, true);
      dismissToast(id);
      setFocusedId(id);
      setOpen(true);
    },
    [markRead, dismissToast],
  );

  const unreadCount = useMemo(
    () => messages.reduce((sum, item) => sum + (item.read ? 0 : 1), 0),
    [messages],
  );

  const value: MessageCenterContextValue = {
    messages,
    toasts,
    unreadCount,
    open,
    focusedId,
    setOpen,
    focusMessage: setFocusedId,
    notify,
    markRead,
    markAllRead,
    removeMessage,
    clearRead,
    muteKey,
    isMuted,
    dismissToast,
    openMessage,
    runAction,
  };

  return (
    <MessageNotifyContext.Provider value={notify}>
      <MessageCenterContext.Provider value={value}>
        {children}
        <MessageToastStack />
      </MessageCenterContext.Provider>
    </MessageNotifyContext.Provider>
  );
}

export function useMessageCenter(): MessageCenterContextValue {
  const context = useContext(MessageCenterContext);
  if (!context) {
    throw new Error("useMessageCenter must be used inside MessageCenterProvider");
  }
  return context;
}

/** Stable notifier for pages: emitting messages does not subscribe the page to
 * message list / toast state changes. */
export function useMessageNotifier(): (input: NotifyInput) => string | null {
  const notify = useContext(MessageNotifyContext);
  if (!notify) {
    throw new Error("useMessageNotifier must be used inside MessageCenterProvider");
  }
  return notify;
}


function MessageToastStack() {
  const { toasts, dismissToast, openMessage, muteKey, isMuted, runAction, markRead } =
    useMessageCenter();
  if (toasts.length === 0) return null;
  return (
    <div className="pointer-events-none fixed right-4 top-12 z-[140] flex w-[340px] max-w-[calc(100vw-2rem)] flex-col gap-2">
      {toasts.map((message) => {
        const meta = LEVEL_META[message.level];
        const interactive = (message.actions?.length ?? 0) > 0;
        const muted = message.key ? isMuted(message.key) : false;
        return (
          <div
            key={message.id}
            className={`pointer-events-auto overflow-hidden rounded-lg border ${meta.border} ${meta.bg} shadow-2xl backdrop-blur-md`}
          >
            <div className="flex items-start gap-2 p-2.5">
              <span
                className={`mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border text-[10px] font-bold ${meta.border} ${meta.text}`}
              >
                {meta.icon}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    className="min-w-0 flex-1 truncate text-left text-xs font-medium text-slate-100 hover:text-sky-300"
                    title="点击打开消息中心查看详情"
                    onClick={() => openMessage(message.id)}
                  >
                    {message.title}
                  </button>
                  <span className="shrink-0 text-[9px] text-slate-500">
                    {new Date(message.createdAt).toLocaleTimeString()}
                  </span>
                  <button
                    type="button"
                    onClick={() => dismissToast(message.id)}
                    className="shrink-0 text-slate-500 hover:text-slate-200"
                    title="关闭气泡"
                  >
                    ✕
                  </button>
                </div>
                <button
                  type="button"
                  className="mt-1 block w-full text-left"
                  onClick={() => openMessage(message.id)}
                >
                  <div className="max-h-9 overflow-hidden whitespace-pre-wrap break-all text-[11px] leading-4 text-slate-300">
                    {message.summary}
                  </div>
                  <div className="mt-1.5 flex flex-wrap items-center gap-1">
                    <span className="rounded bg-ink-800/80 px-1.5 py-0.5 text-[9px] text-slate-400">
                      {message.page}
                    </span>
                    <span className={`rounded px-1.5 py-0.5 text-[9px] ${meta.badge}`}>
                      {meta.label}
                    </span>
                    <span className="rounded bg-ink-800/80 px-1.5 py-0.5 text-[9px] text-slate-400">
                      {interactive ? "交互消息" : "纯提示"}
                    </span>
                  </div>
                </button>
                {(interactive || (message.key && message.muteable !== false)) && (
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {message.actions?.map((action, index) => (
                      <button
                        key={action.id ?? `${action.label}-${index}`}
                        type="button"
                        className={
                          action.tone === "primary"
                            ? "rounded bg-sky-600 px-2 py-0.5 text-[10px] text-white hover:bg-sky-500"
                            : action.tone === "danger"
                              ? "rounded bg-rose-700 px-2 py-0.5 text-[10px] text-white hover:bg-rose-600"
                              : "rounded border border-ink-600 px-2 py-0.5 text-[10px] text-slate-200 hover:bg-ink-800"
                        }
                        onClick={() => {
                          void runAction(message, action).finally(() =>
                            dismissToast(message.id),
                          );
                        }}
                      >
                        {action.label}
                      </button>
                    ))}
                    {message.key && message.muteable !== false && (
                      <button
                        type="button"
                        disabled={muted}
                        className="rounded border border-ink-600 px-2 py-0.5 text-[10px] text-slate-400 hover:bg-ink-800 hover:text-slate-200 disabled:cursor-default disabled:opacity-50"
                        title="本次使用期间不再弹出该消息"
                        onClick={() => {
                          if (message.key) muteKey(message.key);
                          markRead(message.id, true);
                          dismissToast(message.id);
                        }}
                      >
                        {muted ? "本次已不再提示" : "本次使用不再提示"}
                      </button>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}

import { useEffect, useRef, useState } from "react";
import { formatTime } from "../lib/format";
import { LEVEL_META } from "./constants";
import { useMessageCenter } from "./context";
import { BellIcon } from "./icons";
import { PAGE_SIZE_OPTIONS } from "./store";
import { isInteractiveMessage, type AppMessage } from "./types";

const STALE_ACTION_CLS =
  "cursor-not-allowed rounded border border-ink-700 px-2 py-0.5 text-[10px] text-slate-500 opacity-70";

function MessageCard({
  message,
  focused,
  onNavigatePage,
}: {
  message: AppMessage;
  focused: boolean;
  onNavigatePage?: (pageId: string) => void;
}) {
  const {
    markRead,
    removeMessage,
    muteKey,
    isMuted,
    runAction,
  } = useMessageCenter();
  const [expanded, setExpanded] = useState(!message.read || focused);
  const cardRef = useRef<HTMLDivElement | null>(null);
  const meta = LEVEL_META[message.level];
  const interactive = isInteractiveMessage(message);
  const muted = message.key ? isMuted(message.key) : false;
  const liveActions = message.actions ?? [];
  const staleActions = message.staleActions ?? [];

  useEffect(() => {
    if (focused) {
      setExpanded(true);
      cardRef.current?.scrollIntoView({ block: "nearest" });
    }
  }, [focused]);

  return (
    <div
      ref={cardRef}
      className={`rounded-lg border p-2.5 transition-colors ${
        message.read
          ? "border-ink-700 bg-ink-950/70"
          : `${meta.border} bg-ink-900`
      }`}
    >
      <button
        type="button"
        className="flex w-full items-start gap-2 text-left"
        onClick={() => {
          setExpanded((value) => !value);
          if (!message.read) markRead(message.id, true);
        }}
      >
        <span
          className={`mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full border text-[10px] font-bold ${meta.border} ${meta.text}`}
        >
          {meta.icon}
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            {!message.read && (
              <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-sky-400" />
            )}
            <span
              className={`truncate text-xs ${
                message.read
                  ? "font-normal text-slate-300"
                  : "font-semibold text-slate-100"
              }`}
            >
              {message.title}
            </span>
            <span className="ml-auto shrink-0 text-[10px] text-slate-500">
              {formatTime(message.createdAt)}
            </span>
          </span>
          {!expanded && (
            <span className="mt-1 block truncate text-[11px] text-slate-400">
              {message.summary}
            </span>
          )}
          <span className="mt-1 flex flex-wrap items-center gap-1">
            {message.pageId && onNavigatePage ? (
              <span
                role="button"
                tabIndex={0}
                className="rounded bg-ink-800 px-1.5 py-0.5 text-[9px] text-slate-300 hover:bg-sky-900/50 hover:text-sky-300"
                title="跳转到来源页面"
                onClick={(event) => {
                  event.stopPropagation();
                  markRead(message.id, true);
                  onNavigatePage(message.pageId!);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.stopPropagation();
                    markRead(message.id, true);
                    onNavigatePage(message.pageId!);
                  }
                }}
              >
                页面：{message.page}
              </span>
            ) : (
              <span className="rounded bg-ink-800 px-1.5 py-0.5 text-[9px] text-slate-400">
                页面：{message.page}
              </span>
            )}
            <span className={`rounded px-1.5 py-0.5 text-[9px] ${meta.badge}`}>
              {meta.label}
            </span>
            <span className="rounded bg-ink-800 px-1.5 py-0.5 text-[9px] text-slate-400">
              {interactive ? "交互消息" : "纯提示"}
            </span>
            {muted && (
              <span className="rounded bg-ink-800 px-1.5 py-0.5 text-[9px] text-slate-500">
                本次已静默
              </span>
            )}
          </span>
        </span>
        <span className="shrink-0 text-[10px] text-slate-500">
          {expanded ? "▾" : "▸"}
        </span>
      </button>

      {expanded && (
        <>
          <div className="mt-2 max-h-56 overflow-y-auto whitespace-pre-wrap break-words rounded border border-ink-700 bg-ink-950 p-2 text-[11px] leading-relaxed text-slate-300">
            {message.content}
          </div>
          {(liveActions.length > 0 ||
            staleActions.length > 0 ||
            message.key) && (
            <div className="mt-2 flex flex-wrap items-center gap-1.5">
              {liveActions.map((action, index) => (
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
                    void runAction(message, action);
                  }}
                >
                  {action.label}
                </button>
              ))}
              {staleActions.map((action, index) => (
                <button
                  key={action.id ?? `stale-${action.label}-${index}`}
                  type="button"
                  disabled
                  className={STALE_ACTION_CLS}
                  title="应用重启后该交互动作已失效，仅保留历史记录"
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
                  }}
                >
                  {muted ? "本次已不再提示" : "本次使用不再提示"}
                </button>
              )}
            </div>
          )}
          <div className="mt-2 flex items-center gap-2 text-[10px] text-slate-500">
            <button
              type="button"
              className="hover:text-slate-300"
              onClick={() => markRead(message.id, !message.read)}
            >
              {message.read ? "标为未读" : "标为已读"}
            </button>
            <button
              type="button"
              className="hover:text-rose-300"
              onClick={() => removeMessage(message.id)}
            >
              删除
            </button>
          </div>
        </>
      )}
    </div>
  );
}

export function MessageCenterPanel({
  onNavigatePage,
}: {
  onNavigatePage?: (pageId: string) => void;
}) {
  const {
    messages,
    unreadCount,
    counts,
    total,
    page,
    pageSize,
    totalPages,
    filter,
    setFilter,
    setPage,
    setPageSize,
    open,
    setOpen,
    focusedId,
    focusMessage,
    markAllRead,
    clearRead,
  } = useMessageCenter();
  if (!open) return null;
  const readCount = counts.total - counts.unread;

  return (
    <div className="fixed left-14 top-10 bottom-2 z-[130] flex w-[430px] max-w-[calc(100vw-4rem)] flex-col overflow-hidden rounded-xl border border-ink-600 bg-ink-900/95 text-xs shadow-2xl backdrop-blur-md">
      <div className="flex items-center gap-2 border-b border-ink-700 bg-ink-950/70 px-3 py-2.5">
        <span className="text-sky-300">
          <BellIcon size={16} />
        </span>
        <span className="font-medium text-slate-200">消息中心</span>
        <span className="rounded bg-ink-800 px-1.5 py-0.5 text-[10px] text-slate-400">
          未读 {unreadCount}
        </span>
        <div className="ml-auto flex items-center gap-2 text-[10px]">
          <button
            type="button"
            className="text-slate-400 hover:text-sky-300 disabled:opacity-40"
            disabled={unreadCount === 0}
            onClick={markAllRead}
          >
            全部已读
          </button>
          <button
            type="button"
            className="text-slate-400 hover:text-rose-300 disabled:opacity-40"
            disabled={readCount === 0}
            onClick={clearRead}
          >
            清除已读
          </button>
          <button
            type="button"
            className="text-slate-400 hover:text-slate-200"
            onClick={() => {
              setOpen(false);
              focusMessage(null);
            }}
            title="关闭消息中心"
          >
            ✕
          </button>
        </div>
      </div>
      <div className="flex items-center gap-1 border-b border-ink-700 bg-ink-950/40 px-3 py-1.5 text-[11px]">
        {(
          [
            ["all", `全部（${counts.total}）`],
            ["unread", `未读（${counts.unread}）`],
            ["interactive", `交互消息（${counts.interactive}）`],
          ] as const
        ).map(([value, label]) => (
          <button
            key={value}
            type="button"
            onClick={() => setFilter(value)}
            className={`rounded px-2 py-0.5 ${
              filter === value
                ? "bg-ink-700 text-sky-300"
                : "text-slate-400 hover:bg-ink-800 hover:text-slate-200"
            }`}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 space-y-2 overflow-y-auto p-2.5">
        {messages.length === 0 && (
          <div className="py-10 text-center text-[11px] text-slate-500">
            {counts.total === 0
              ? "暂无消息。页面运行时的提示、警告和需要处理的交互消息都会汇总到这里并持久保存。"
              : "当前筛选条件下没有消息。"}
          </div>
        )}
        {messages.map((message) => (
          <MessageCard
            key={message.id}
            message={message}
            focused={focusedId === message.id}
            onNavigatePage={
              onNavigatePage
                ? (pageId) => {
                    setOpen(false);
                    focusMessage(null);
                    onNavigatePage(pageId);
                  }
                : undefined
            }
          />
        ))}
      </div>
      <div className="flex items-center gap-2 border-t border-ink-700 bg-ink-950/60 px-3 py-2 text-[10px] text-slate-400">
        <span>共 {total} 条</span>
        <select
          aria-label="每页条数"
          value={pageSize}
          onChange={(event) => setPageSize(Number(event.target.value))}
          className="rounded border border-ink-700 bg-ink-900 px-1 py-0.5 text-[10px] text-slate-300 outline-none hover:border-ink-500"
        >
          {PAGE_SIZE_OPTIONS.map((size) => (
            <option key={size} value={size}>
              {size} 条/页
            </option>
          ))}
        </select>
        <span className="ml-auto">
          第 {page} / {totalPages} 页
        </span>
        <button
          type="button"
          className="rounded border border-ink-700 px-2 py-0.5 text-slate-300 hover:bg-ink-800 hover:text-sky-300 disabled:cursor-default disabled:opacity-40"
          disabled={page <= 1}
          onClick={() => setPage(page - 1)}
        >
          上一页
        </button>
        <button
          type="button"
          className="rounded border border-ink-700 px-2 py-0.5 text-slate-300 hover:bg-ink-800 hover:text-sky-300 disabled:cursor-default disabled:opacity-40"
          disabled={page >= totalPages}
          onClick={() => setPage(page + 1)}
        >
          下一页
        </button>
      </div>
    </div>
  );
}

/** Slim global rail entry: graphical message center button + unread badge. */
export function MessageCenterRail({
  onNavigatePage,
}: {
  onNavigatePage?: (pageId: string) => void;
}) {
  const { unreadCount, open, setOpen } = useMessageCenter();
  return (
    <aside className="flex w-11 shrink-0 flex-col items-center border-r border-ink-700 bg-ink-900/70 py-2">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        title="消息中心"
        className={`relative flex h-9 w-9 flex-col items-center justify-center rounded-lg border text-[9px] transition-colors ${
          open
            ? "border-sky-500 bg-sky-950/50 text-sky-300"
            : "border-transparent text-slate-400 hover:border-ink-600 hover:bg-ink-800 hover:text-slate-200"
        }`}
      >
        <BellIcon size={18} />
        {unreadCount > 0 && (
          <span className="absolute -right-1 -top-1 min-w-4 rounded-full bg-rose-500 px-1 text-center text-[9px] font-semibold leading-4 text-white">
            {unreadCount > 99 ? "99+" : unreadCount}
          </span>
        )}
      </button>
      <span className="mt-0.5 text-[9px] text-slate-500">消息</span>
      <MessageCenterPanel onNavigatePage={onNavigatePage} />
    </aside>
  );
}

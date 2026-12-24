import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Toolbox from "./Toolbox";
import CodeBlock, { formatTerminalTranscript } from "./CodeBlock";
import CloudView from "./CloudView";
import RegistryView from "./RegistryView";
import ArchitectureView from "./ArchitectureView";
import AlertsView from "./AlertsView";
import ActivityView from "./ActivityView";
import ReleaseView from "./ReleaseView";
import {
  MessageCenterProvider,
  MessageCenterRail,
  useMessageNotifier,
} from "./MessageCenter";
import {
  ContextMenu,
  Modal,
  SidebarPanel,
  contextMenuPosition,
  useResizableSidebar,
} from "./Sidebar";
import { WindowControls } from "./shell/WindowControls";
import { checkForAppUpdate } from "./shell/updater";
import { HostForm, HostBatchForm } from "./workspace/HostForms";
import { TerminalPane } from "./workspace/TerminalPane";
import type { Host } from "./workspace/types";

interface PolicyRule {
  id: string;
  description: string;
  pattern: string;
  effect: "deny" | "require_confirm";
  hosts: string[];
}

interface KnownHost {
  host: string;
  port: number;
  fingerprint: string;
  updated_at: string;
}

interface ImportSummary {
  path: string;
  total_entries: number;
  added: string[];
  skipped: { name: string; reason: string }[];
}

interface ExecResult {
  stdout: string;
  stderr: string;
  exit_code: number;
}

interface SessionTab {
  id: string;
  host: Host;
}

interface HostContextMenu {
  host: Host;
  x: number;
  y: number;
  multi: boolean;
}

const RIGHT_MIN = 300;
const RIGHT_MAX = 760;
const MAIN_MIN = 320;
const LEFT_WIDTH_KEY = "mediterranean.layout.leftWidth";
const RIGHT_WIDTH_KEY = "mediterranean.layout.rightWidth";

function readStoredWidth(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    const value = Number(raw);
    if (Number.isFinite(value)) return Math.min(max, Math.max(min, value));
  } catch {
    /* ignore storage errors */
  }
  return fallback;
}

function createTabId(): string {
  try {
    return crypto.randomUUID();
  } catch {
    return `tab-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  }
}

interface PromptEvent {
  id: string;
  kind: string;
  title: string;
  message: string;
  host?: string;
  command?: string;
  rule_id?: string;
  reason?: string;
}

interface ApprovalRequest {
  id: string;
  kind: string;
  target: string;
  command: string;
  rule_id: string;
  reason: string;
  status: string;
  created_at: number;
  expires_at: number;
  decided_at?: number | null;
  decided_via?: string | null;
  consumed_at?: number | null;
}





function AppContent() {
  const [hosts, setHosts] = useState<Host[]>([]);
  const [tabs, setTabs] = useState<SessionTab[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [showAdd, setShowAdd] = useState(false);
  const [editingHost, setEditingHost] = useState<Host | null>(null);
  const [selectedHostIds, setSelectedHostIds] = useState<string[]>([]);
  const [showBatchEdit, setShowBatchEdit] = useState(false);
  const [contextMenu, setContextMenu] = useState<HostContextMenu | null>(null);
  const [view, setView] = useState<
    "workspace" | "cloud" | "registry" | "release" | "architecture" | "alerts" | "activity"
  >("workspace");
  const [prompt, setPrompt] = useState<PromptEvent | null>(null);
  const [pendingApprovals, setPendingApprovals] = useState<ApprovalRequest[]>([]);
  const [approvalBusy, setApprovalBusy] = useState(false);
  const [rules, setRules] = useState<PolicyRule[] | null>(null);
  const [knownHosts, setKnownHosts] = useState<KnownHost[] | null>(null);
  const notify = useMessageNotifier();
  const reportError = (title: string, err: unknown) => {
    const text = String(err);
    notify({
      level: "error",
      title,
      summary: text.slice(0, 90),
      content: text,
      page: "工作台",
      pageId: "workspace",
    });
  };

  const [showExec, setShowExec] = useState(false);
  const [showToolbox, setShowToolbox] = useState(false);
  const [sessionIds, setSessionIds] = useState<Record<string, string | null>>({});
  const [execCmd, setExecCmd] = useState("");
  const [execBusy, setExecBusy] = useState(false);
  const [rightWidth, setRightWidth] = useState(() =>
    readStoredWidth(RIGHT_WIDTH_KEY, 480, RIGHT_MIN, RIGHT_MAX),
  );
  const terminalWriters = useRef<Record<string, (data: string) => void>>({});
  const hostClickTimer = useRef<number | null>(null);
  const suppressHostClickRef = useRef(false);

  const activeTab = tabs.find((tab) => tab.id === activeId) ?? null;
  const activeHost = activeTab?.host ?? null;
  const selectedHosts = hosts.filter((host) => selectedHostIds.includes(host.id));
  const activeSessionId = activeId ? sessionIds[activeId] ?? null : null;
  const hasRightPanel = (showToolbox && !!activeHost) || rules !== null || knownHosts !== null;
  const leftSidebar = useResizableSidebar(
    LEFT_WIDTH_KEY,
    288,
    hasRightPanel ? rightWidth : 0,
  );
  const leftWidth = leftSidebar.width;

  const writeToTerminal = useCallback((tabId: string, text: string) => {
    const writer = terminalWriters.current[tabId];
    if (writer) {
      writer(text);
      return true;
    }
    return false;
  }, []);

  const loadHosts = useCallback(async () => {
    try {
      const list = await invoke<Host[]>("list_hosts");
      setHosts(list);
      setSelectedHostIds((prev) =>
        prev.filter((id) => list.some((host) => host.id === id)),
      );
    } catch (err) {
      reportError("加载主机列表失败", err);
    }
  }, [notify]);

  useEffect(() => {
    loadHosts();
  }, [loadHosts]);

  // 每次启动检测 GitHub Release 新版本，有更新则自动下载安装并重启。
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void checkForAppUpdate(notify);
    }, 1200);
    return () => window.clearTimeout(timer);
  }, [notify]);

  useEffect(() => {
    if (showBatchEdit && selectedHosts.length <= 1) {
      setShowBatchEdit(false);
    }
  }, [showBatchEdit, selectedHosts.length]);

  useEffect(() => {
    const unlisten = listen<PromptEvent>("prompt://request", (event) => {
      setPrompt(event.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  // 轮询 CLI/AI 通过审批队列发来的高风险确认请求（非本窗口发起）。
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const refresh = async () => {
      try {
        const list = await invoke<ApprovalRequest[]>("list_pending_approvals");
        setPendingApprovals(list);
      } catch {
        /* ignore transient errors */
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 2000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    try {
      window.localStorage.setItem(RIGHT_WIDTH_KEY, String(rightWidth));
    } catch {
      /* ignore storage errors */
    }
  }, [rightWidth]);

  function createSession(host: Host) {
    const id = createTabId();
    setTabs((prev) => [...prev, { id, host }]);
    setActiveId(id);
  }

  function openHost(host: Host) {
    const existing = tabs.find((tab) => tab.host.id === host.id);
    if (existing) {
      setActiveId(existing.id);
    } else {
      createSession(host);
    }
  }

  function queueHostClick(host: Host) {
    if (hostClickTimer.current !== null) {
      window.clearTimeout(hostClickTimer.current);
      hostClickTimer.current = null;
    }
    hostClickTimer.current = window.setTimeout(() => {
      hostClickTimer.current = null;
      openHost(host);
    }, 300);
  }

  function cancelQueuedHostClick() {
    if (hostClickTimer.current !== null) {
      window.clearTimeout(hostClickTimer.current);
      hostClickTimer.current = null;
    }
  }

  function startHostDragSelect(
    event: React.MouseEvent<HTMLLIElement>,
    anchorIndex: number,
  ) {
    if (event.button !== 0) return;
    const startX = event.clientX;
    const startY = event.clientY;
    const scroller = event.currentTarget.closest(
      ".overflow-y-auto",
    ) as HTMLElement | null;
    let moved = false;
    let lastX = startX;
    let lastY = startY;
    let latestIds: string[] = [];
    let rafId = 0;

    const indexAtPoint = (x: number, y: number): number | null => {
      const el = document.elementFromPoint(x, y);
      const li = el?.closest("[data-host-index]") as HTMLElement | null;
      if (!li) return null;
      const parsed = Number(li.dataset.hostIndex);
      return Number.isInteger(parsed) ? parsed : null;
    };

    const updateSelectionAt = (x: number, y: number) => {
      const current = indexAtPoint(x, y);
      if (current === null) return;
      const start = Math.min(anchorIndex, current);
      const end = Math.max(anchorIndex, current);
      latestIds = hosts.slice(start, end + 1).map((host) => host.id);
      setSelectedHostIds(latestIds);
    };

    const tick = () => {
      if (!moved) {
        rafId = window.requestAnimationFrame(tick);
        return;
      }
      if (scroller) {
        const rect = scroller.getBoundingClientRect();
        let delta = 0;
        if (lastY < rect.top + 28) delta = -10;
        else if (lastY > rect.bottom - 28) delta = 10;
        if (delta !== 0) {
          const before = scroller.scrollTop;
          scroller.scrollTop += delta;
          if (scroller.scrollTop !== before) updateSelectionAt(lastX, lastY);
        }
      }
      rafId = window.requestAnimationFrame(tick);
    };

    const onMove = (moveEvent: MouseEvent) => {
      lastX = moveEvent.clientX;
      lastY = moveEvent.clientY;
      if (
        !moved &&
        Math.abs(moveEvent.clientX - startX) < 4 &&
        Math.abs(moveEvent.clientY - startY) < 4
      ) {
        return;
      }
      if (!moved) {
        moved = true;
        document.body.style.userSelect = "none";
        window.getSelection()?.removeAllRanges();
      }
      updateSelectionAt(moveEvent.clientX, moveEvent.clientY);
    };

    const onUp = () => {
      window.cancelAnimationFrame(rafId);
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      if (moved) {
        suppressHostClickRef.current = true;
        window.setTimeout(() => {
          suppressHostClickRef.current = false;
        }, 0);
        if (latestIds.length <= 1) setSelectedHostIds([]);
      }
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    rafId = window.requestAnimationFrame(tick);
  }

  function closeTab(tabId: string) {
    setTabs((prev) => {
      const index = prev.findIndex((t) => t.id === tabId);
      if (index < 0) return prev;
      const remaining = prev.filter((t) => t.id !== tabId);
      setActiveId((current) => {
        if (current !== tabId) return current;
        if (remaining.length === 0) return null;
        const next = remaining[Math.min(index, remaining.length - 1)];
        return next.id;
      });
      return remaining;
    });
    setSessionIds((prev) => {
      if (!(tabId in prev)) return prev;
      const next = { ...prev };
      delete next[tabId];
      return next;
    });
  }

  function startRightResize(event: React.MouseEvent) {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = rightWidth;
    const otherWidth = leftWidth;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    const onMove = (moveEvent: MouseEvent) => {
      const delta = moveEvent.clientX - startX;
      const maxAllowed = Math.min(
        RIGHT_MAX,
        Math.max(RIGHT_MIN, window.innerWidth - otherWidth - MAIN_MIN),
      );
      setRightWidth(Math.min(maxAllowed, Math.max(RIGHT_MIN, startWidth - delta)));
    };
    const onUp = () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  async function respondPrompt(approved: boolean) {
    if (!prompt) return;
    const id = prompt.id;
    setPrompt(null);
    try {
      await invoke("respond_prompt", { id, approved });
    } catch (err) {
      reportError("响应确认请求失败", err);
    }
  }

  async function respondApproval(approval: ApprovalRequest, approved: boolean) {
    setApprovalBusy(true);
    try {
      await invoke("respond_approval", { id: approval.id, approved });
      setPendingApprovals((prev) => prev.filter((item) => item.id !== approval.id));
    } catch (err) {
      reportError(approved ? "批准请求失败" : "拒绝请求失败", err);
    } finally {
      setApprovalBusy(false);
    }
  }

  async function removeHost(host: Host) {
    if (host.managed_by === "cloud") {
      notify({
        level: "warning",
        title: "云同步主机不可删除",
        summary: "云同步自动创建的主机不可删除，请编辑主机配置 SSH 凭据。",
        content: "云同步自动创建的主机不可删除，请编辑主机配置 SSH 凭据。",
        page: "工作台",
        pageId: "workspace",
        key: "host-cloud-cannot-delete",
      });
      return;
    }
    if (!confirm(`确定移除主机「${host.name}」？其保存的凭据也会被删除。`)) return;
    setContextMenu(null);
    try {
      await invoke("remove_host", { hostRef: host.id });
      if (editingHost?.id === host.id) setEditingHost(null);
      setTabs((prev) => {
        const removedIndex = prev.findIndex((t) => t.host.id === host.id);
        const remaining = prev.filter((t) => t.host.id !== host.id);
        setActiveId((current) => {
          const currentTab = prev.find((t) => t.id === current);
          if (currentTab?.host.id !== host.id) return current;
          if (remaining.length === 0) return null;
          const next = remaining[Math.min(Math.max(removedIndex, 0), remaining.length - 1)];
          return next.id;
        });
        return remaining;
      });
      setSessionIds((prev) => {
        const next: Record<string, string | null> = {};
        for (const tab of tabs) {
          if (tab.host.id !== host.id && tab.id in prev) next[tab.id] = prev[tab.id];
        }
        return next;
      });
      await loadHosts();
      notify({
        level: "success",
        title: "主机已移除",
        summary: `已移除主机「${host.name}」及其保存的凭据`,
        page: "工作台",
        pageId: "workspace",
      });
    } catch (err) {
      reportError("移除主机失败", err);
    }
  }

  async function importSshConfig() {
    try {
      const summary = await invoke<ImportSummary>("import_ssh_config", {
        file: null,
      });
      const lines = [
        `从 ${summary.path} 导入：${summary.total_entries} 条，新增 ${summary.added.length} 台，跳过 ${summary.skipped.length} 台`,
      ];
      if (summary.added.length > 0) {
        lines.push(`新增：${summary.added.join(", ")}`);
      }
      for (const skip of summary.skipped) {
        lines.push(`跳过 ${skip.name}：${skip.reason}`);
      }
      notify({
        level: summary.skipped.length > 0 ? "warning" : "success",
        title: "SSH 配置导入完成",
        summary: lines[0],
        content: lines.join("\n"),
        page: "工作台",
        pageId: "workspace",
      });
      await loadHosts();
    } catch (err) {
      reportError("导入 SSH 配置失败", err);
    }
  }

  async function openKnownHosts() {
    if (knownHosts !== null) {
      setKnownHosts(null);
      return;
    }
    setShowToolbox(false);
    setRules(null);
    try {
      setKnownHosts(await invoke<KnownHost[]>("list_known_hosts"));
    } catch (err) {
      reportError("加载已知主机失败", err);
    }
  }

  async function forgetKnownHost(item: KnownHost) {
    if (!confirm(`移除对 ${item.host}:${item.port} 的信任？下次连接会重新询问指纹。`)) {
      return;
    }
    try {
      await invoke("remove_known_host", {
        host: item.host,
        port: item.port,
      });
      setKnownHosts(await invoke<KnownHost[]>("list_known_hosts"));
      notify({
        level: "success",
        title: "已移除主机信任",
        summary: `${item.host}:${item.port}`,
        page: "工作台",
        pageId: "workspace",
      });
    } catch (err) {
      reportError("移除主机信任失败", err);
    }
  }

  async function toggleRules() {
    if (rules) {
      setRules(null);
      return;
    }
    setShowToolbox(false);
    setKnownHosts(null);
    try {
      setRules(await invoke<PolicyRule[]>("policy_rules"));
    } catch (err) {
      reportError("加载策略规则失败", err);
    }
  }

  async function runQuickExec(e: React.FormEvent) {
    e.preventDefault();
    if (!activeHost || !execCmd.trim() || execBusy) return;
    const command = execCmd.trim();
    const targetTabId = activeId;
    setExecBusy(true);
    try {
      const res = await invoke<ExecResult>("exec_command", {
        hostRef: activeHost.id,
        command,
        sessionId: activeSessionId,
      });
      const transcript = formatTerminalTranscript(
        command,
        res.stdout,
        res.stderr,
        res.exit_code,
      );
      if (!targetTabId || !writeToTerminal(targetTabId, transcript)) {
        const plain = transcript.replace(/\x1b\[[0-9;]*m/g, "");
        notify({
          level: res.exit_code === 0 ? "info" : "warning",
          title: "快速执行输出",
          summary: plain.slice(0, 90),
          content: plain,
          page: "工作台",
          pageId: "workspace",
        });
      }
      setExecCmd("");
    } catch (err) {
      const message = String(err);
      if (targetTabId) {
        writeToTerminal(targetTabId, `\r\n\x1b[31m$ ${command}\r\n${message}\x1b[0m\r\n`);
      } else {
        reportError("快速执行失败", message);
      }
    } finally {
      setExecBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col bg-ink-950 text-slate-200">
      <header
        data-tauri-drag-region
        className="flex h-8 shrink-0 select-none items-stretch border-b border-ink-700 bg-ink-900 pl-3"
      >
        <div
          data-tauri-drag-region
          className="flex min-w-0 flex-1 items-center gap-3"
        >
          <span
            data-tauri-drag-region
            className="text-sm font-semibold tracking-wide text-sky-400"
          >
            Mediterranean
          </span>
          <span data-tauri-drag-region className="text-xs text-slate-500">
            v{__APP_VERSION__}
          </span>
          <nav
            data-tauri-drag-region
            className="ml-1 flex items-center gap-1 text-xs"
          >
            <button
              onClick={() => setView("workspace")}
              className={`rounded px-2.5 py-1 ${
                view === "workspace"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              工作台
            </button>
            <button
              onClick={() => setView("cloud")}
              className={`rounded px-2.5 py-1 ${
                view === "cloud"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              云平台
            </button>
            <button
              onClick={() => setView("registry")}
              className={`rounded px-2.5 py-1 ${
                view === "registry"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              注册配置中心
            </button>
            <button
              onClick={() => setView("release")}
              className={`rounded px-2.5 py-1 ${
                view === "release"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              发版与代码
            </button>
            <button
              onClick={() => setView("architecture")}
              className={`rounded px-2.5 py-1 ${
                view === "architecture"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              架构
            </button>
            <button
              onClick={() => setView("alerts")}
              className={`rounded px-2.5 py-1 ${
                view === "alerts"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              预警
            </button>
            <button
              onClick={() => setView("activity")}
              className={`rounded px-2.5 py-1 ${
                view === "activity"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              执行记录
            </button>
          </nav>
        </div>
        <WindowControls />
      </header>

      <div className="flex min-h-0 min-w-0 flex-1">
        <MessageCenterRail
          onNavigatePage={(pageId) => {
            const pages = [
              "workspace",
              "cloud",
              "registry",
              "release",
              "architecture",
              "alerts",
              "activity",
            ];
            if (pages.includes(pageId)) {
              setView(pageId as typeof view);
            }
          }}
        />
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {view === "cloud" ? (
        <CloudView />
      ) : view === "registry" ? (
        <RegistryView />
      ) : view === "release" ? (
        <ReleaseView />
      ) : view === "architecture" ? (
        <ArchitectureView />
      ) : view === "alerts" ? (
        <AlertsView />
      ) : view === "activity" ? (
        <ActivityView />
      ) : (
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <SidebarPanel
          title="主机"
          width={leftWidth}
          resizerTitle="拖动调整左侧主机栏宽度"
          onResizeStart={leftSidebar.startResize}
          actions={
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => loadHosts()}
                className="rounded border border-ink-600 px-2 py-1 text-xs text-slate-300 hover:bg-ink-800"
                title="重新加载主机列表"
              >
                刷新
              </button>
              <button
                onClick={importSshConfig}
                className="rounded border border-ink-600 px-2 py-1 text-xs text-slate-300 hover:bg-ink-800"
                title="从 ~/.ssh/config 导入主机"
              >
                导入
              </button>
              <button
                onClick={() => {
                  setEditingHost(null);
                  setShowAdd(true);
                }}
                className="rounded bg-sky-600 px-2 py-1 text-xs text-white hover:bg-sky-500"
              >
                + 添加
              </button>
            </div>
          }
        >

            {hosts.length === 0 && !showAdd && (
              <div className="px-2 py-6 text-center text-xs text-slate-500">
                还没有主机，点击「+ 添加」或「导入配置」录入。
              </div>
            )}
            {selectedHostIds.length > 1 && (
              <div className="mb-2 flex items-center justify-between gap-2 rounded border border-sky-800/60 bg-sky-950/40 px-2 py-1 text-[11px] text-sky-200">
                <span>已选中 {selectedHostIds.length} 台主机，右键可批量编辑</span>
                <button
                  onClick={() => setSelectedHostIds([])}
                  className="shrink-0 text-slate-400 hover:text-slate-200"
                >
                  取消
                </button>
              </div>
            )}
            <ul className="space-y-1.5">
              {hosts.map((host, index) => {
                const hostTabs = tabs.filter((t) => t.host.id === host.id);
                const active = activeHost?.id === host.id;
                const open = hostTabs.length > 0;
                const multiSelected = selectedHostIds.includes(host.id);
                return (
                  <li
                    key={host.id}
                    data-host-index={index}
                    onMouseDown={(event) => startHostDragSelect(event, index)}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      const multi =
                        selectedHostIds.length > 1 &&
                        selectedHostIds.includes(host.id);
                      if (!multi && selectedHostIds.length > 0) {
                        setSelectedHostIds([]);
                      }
                      setContextMenu({
                        host,
                        multi,
                        ...contextMenuPosition(event, multi ? 164 : 132),
                      });
                    }}
                    className={`group rounded border px-2.5 py-2 text-xs ${
                      multiSelected
                        ? "border-sky-500 bg-sky-950/50 ring-1 ring-sky-500/40"
                        : active
                          ? "border-sky-500 bg-ink-800"
                          : "border-ink-700 bg-ink-900 hover:border-ink-600 hover:bg-ink-800/60"
                    }`}
                  >
                    <button
                      className="w-full min-w-0 text-left"
                      onClick={(event) => {
                        if (suppressHostClickRef.current) {
                          suppressHostClickRef.current = false;
                          event.preventDefault();
                          return;
                        }
                        if (event.detail === 1) {
                          setSelectedHostIds([]);
                          queueHostClick(host);
                        } else {
                          cancelQueuedHostClick();
                        }
                      }}
                      onDoubleClick={(event) => {
                        if (suppressHostClickRef.current) {
                          suppressHostClickRef.current = false;
                          event.preventDefault();
                          return;
                        }
                        event.preventDefault();
                        setSelectedHostIds([]);
                        cancelQueuedHostClick();
                        createSession(host);
                      }}
                      title="单击切换已有会话，双击打开新会话；按住左键上下拖拽可多选，右键编辑/批量编辑/移除"
                    >
                      <div className="flex items-center gap-1.5 truncate font-medium text-slate-200">
                        {open && (
                          <span
                            className={`inline-block h-1.5 w-1.5 shrink-0 rounded-full ${
                              active ? "bg-emerald-400" : "bg-slate-500"
                            }`}
                          />
                        )}
                        <span className="truncate">{host.name}</span>
                        {open && hostTabs.length > 1 && (
                          <span className="ml-auto shrink-0 rounded bg-ink-700 px-1.5 py-0.5 text-[10px] font-normal text-slate-400">
                            {hostTabs.length} 个会话
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-1.5 truncate text-slate-500">
                        <span className="truncate">
                          {host.username}@{host.address}:{host.port}
                        </span>
                        {host.managed_by === "cloud" && (
                          <span
                            className="shrink-0 rounded bg-emerald-950/70 px-1 py-0.5 text-[9px] text-emerald-300"
                            title={`云同步自动创建（${host.cloud_provider ?? "cloud"}），不可删除`}
                          >
                            云端自动
                          </span>
                        )}
                      </div>
                    </button>
                    {host.tags.length > 0 && (
                      <div className="mt-1 flex flex-wrap gap-1">
                        {host.tags.map((tag) => (
                          <span
                            key={tag}
                            className="rounded bg-ink-700 px-1.5 py-0.5 text-[10px] text-slate-400"
                          >
                            {tag}
                          </span>
                        ))}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          
        </SidebarPanel>

        <main className="relative z-0 flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <div className="flex shrink-0 items-stretch border-b border-ink-700 bg-ink-900 text-xs">
            <div className="flex min-w-0 flex-1 items-end gap-1 overflow-x-auto px-2 pt-1.5">
              {tabs.map((tab, index) => {
                const active = tab.id === activeId;
                const sameHostBefore = tabs
                  .slice(0, index + 1)
                  .filter((t) => t.host.id === tab.host.id).length;
                const sameHostTotal = tabs.filter(
                  (t) => t.host.id === tab.host.id,
                ).length;
                const label =
                  sameHostTotal > 1
                    ? `${tab.host.name} #${sameHostBefore}`
                    : tab.host.name;
                return (
                  <div
                    key={tab.id}
                    className={`group flex shrink-0 items-center gap-2 rounded-t border border-b-0 px-2.5 py-1.5 ${
                      active
                        ? "border-ink-600 bg-ink-950 text-sky-300"
                        : "border-transparent text-slate-400 hover:bg-ink-800"
                    }`}
                  >
                    <button onClick={() => setActiveId(tab.id)}>
                      {label}
                    </button>
                    <button
                      onClick={() => closeTab(tab.id)}
                      className="text-slate-500 hover:text-rose-400"
                      title="关闭会话"
                    >
                      ✕
                    </button>
                  </div>
                );
              })}
              {tabs.length === 0 && (
                <span className="px-1 pb-1.5 text-slate-600">会话标签</span>
              )}
            </div>
            <div className="flex shrink-0 items-center gap-1.5 border-l border-ink-700/60 px-2">
              <button
                onClick={openKnownHosts}
                className={`rounded border px-2 py-0.5 text-[11px] ${
                  knownHosts !== null
                    ? "border-sky-500 bg-ink-800 text-sky-300"
                    : "border-ink-600 text-slate-300 hover:bg-ink-800"
                }`}
              >
                已知主机
              </button>
              <button
                onClick={toggleRules}
                className={`rounded border px-2 py-0.5 text-[11px] ${
                  rules !== null
                    ? "border-sky-500 bg-ink-800 text-sky-300"
                    : "border-ink-600 text-slate-300 hover:bg-ink-800"
                }`}
              >
                策略规则
              </button>
            </div>
          </div>

          {tabs.length > 0 ? (
            <>
              {activeHost && (
                <>
                  <div className="flex items-center justify-between border-b border-ink-700 bg-ink-900/60 px-4 py-1.5 text-xs">
                    <span className="truncate text-slate-400">
                      会话：
                      <span className="text-sky-400">
                        {activeHost.username}@{activeHost.address}:
                        {activeHost.port}
                      </span>
                    </span>
                    <div className="flex items-center gap-2">
                      <button
                        onClick={() => setShowExec((v) => !v)}
                        className={`rounded border px-2 py-0.5 ${
                          showExec
                            ? "border-sky-500 text-sky-300"
                            : "border-ink-600 text-slate-300 hover:bg-ink-800"
                        }`}
                      >
                        快速执行
                      </button>
                      <button
                        onClick={() => {
                          if (!showToolbox) {
                            setRules(null);
                            setKnownHosts(null);
                          }
                          setShowToolbox((v) => !v);
                        }}
                        className={`rounded border px-2 py-0.5 ${
                          showToolbox
                            ? "border-sky-500 text-sky-300"
                            : "border-ink-600 text-slate-300 hover:bg-ink-800"
                        }`}
                      >
                        工具箱
                      </button>
                      <button
                        onClick={() => {
                          if (activeId) closeTab(activeId);
                        }}
                        className="text-slate-400 hover:text-slate-200"
                      >
                        关闭会话
                      </button>
                    </div>
                  </div>

                  {showExec && (
                    <div className="border-b border-ink-700 bg-ink-900/40 px-4 py-2 text-xs">
                      <form onSubmit={runQuickExec} className="flex items-center gap-2">
                        <span className="text-slate-500">$</span>
                        <input
                          className="flex-1 rounded border border-ink-600 bg-ink-950 px-2 py-1.5 font-mono text-slate-200 outline-none focus:border-sky-500"
                          placeholder="输入要在此主机执行的命令（在当前主会话输出结果，受策略规则约束）"
                          value={execCmd}
                          onChange={(e) => setExecCmd(e.target.value)}
                          disabled={execBusy}
                        />
                        <button
                          type="submit"
                          disabled={execBusy || !execCmd.trim()}
                          className="rounded bg-sky-600 px-3 py-1.5 text-white hover:bg-sky-500 disabled:opacity-50"
                        >
                          {execBusy ? "执行中…" : "执行"}
                        </button>
                      </form>
                    </div>
                  )}

                  <div className="flex min-h-0 flex-1 flex-col">
                    {tabs.map((tab) => (
                      <div
                        key={tab.id}
                        className="min-h-0 min-w-0 flex-1 overflow-hidden bg-ink-950"
                        style={{ display: tab.id === activeId ? "block" : "none" }}
                      >
                        <TerminalPane
                          host={tab.host}
                          active={tab.id === activeId}
                          onSessionId={(sid) =>
                            setSessionIds((prev) => {
                              if ((prev[tab.id] ?? null) === sid) return prev;
                              return { ...prev, [tab.id]: sid };
                            })
                          }
                          registerWriter={(writer) => {
                            if (writer) {
                              terminalWriters.current[tab.id] = writer;
                            } else {
                              delete terminalWriters.current[tab.id];
                            }
                          }}
                        />
                      </div>
                    ))}
                  </div>
                </>
              )}
            </>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center text-center text-sm text-slate-500">
              <div className="mb-2 text-2xl font-light text-slate-400">
                Mediterranean
              </div>
              <div>从左侧选择一台主机开始 SSH 会话</div>
              <div className="mt-1 text-xs text-slate-600">
                凭据加密存储 · 主机密钥校验 · 高危命令策略拦截 · 多会话标签
              </div>
            </div>
          )}
        </main>

        {hasRightPanel && (
          <div
            role="separator"
            aria-orientation="vertical"
            title="拖动调整右侧面板宽度"
            onMouseDown={(event) => startRightResize(event)}
            className="relative z-20 w-1 shrink-0 cursor-col-resize bg-ink-800/80 transition-colors hover:bg-sky-500/70 active:bg-sky-500"
          />
        )}

        {showToolbox && activeHost && (
          <aside
            className="relative z-10 shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs"
            style={{ width: rightWidth }}
          >
            <Toolbox
              key={activeId ?? activeHost.id}
              host={activeHost}
              sessionId={activeSessionId}
              onTerminalOutput={(text) => {
                if (activeId) writeToTerminal(activeId, text);
              }}
              onClose={() => setShowToolbox(false)}
            />
          </aside>
        )}

        {rules && (
          <aside
            className="relative z-10 shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs"
            style={{ width: rightWidth }}
          >
            <div className="mb-2 flex items-center justify-between">
              <span className="font-medium text-slate-300">
                策略规则（{rules.length}）
              </span>
              <button
                onClick={() => setRules(null)}
                className="text-slate-400 hover:text-slate-200"
              >
                关闭
              </button>
            </div>
            <ul className="space-y-2">
              {rules.map((rule) => (
                <li
                  key={rule.id}
                  className="rounded border border-ink-700 bg-ink-950 p-2"
                >
                  <div className="flex items-center gap-2">
                    <span
                      className={`rounded px-1.5 py-0.5 text-[10px] ${
                        rule.effect === "deny"
                          ? "bg-rose-900/60 text-rose-300"
                          : "bg-amber-900/50 text-amber-300"
                      }`}
                    >
                      {rule.effect === "deny" ? "拒绝" : "需确认"}
                    </span>
                    <span className="font-mono text-slate-400">{rule.id}</span>
                  </div>
                  <div className="mt-1 text-slate-300">{rule.description}</div>
                  <div className="mt-1 break-all font-mono text-[10px] text-slate-600">
                    {rule.pattern}
                  </div>
                </li>
              ))}
            </ul>
          </aside>
        )}

        {knownHosts !== null && (
          <aside
            className="relative z-10 shrink-0 overflow-y-auto border-l border-ink-700 bg-ink-900 p-3 text-xs"
            style={{ width: rightWidth }}
          >
            <div className="mb-2 flex items-center justify-between">
              <span className="font-medium text-slate-300">
                已知主机（{knownHosts.length}）
              </span>
              <button
                onClick={() => setKnownHosts(null)}
                className="text-slate-400 hover:text-slate-200"
              >
                关闭
              </button>
            </div>
            {knownHosts.length === 0 && (
              <div className="py-4 text-center text-slate-500">
                还没有信任过任何主机密钥。
              </div>
            )}
            <ul className="space-y-2">
              {knownHosts.map((item) => (
                <li
                  key={`${item.host}:${item.port}`}
                  className="rounded border border-ink-700 bg-ink-950 p-2"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-mono text-slate-300">
                      {item.host}:{item.port}
                    </span>
                    <button
                      onClick={() => forgetKnownHost(item)}
                      className="text-rose-400 hover:text-rose-300"
                    >
                      移除信任
                    </button>
                  </div>
                  <div className="mt-1 break-all font-mono text-[10px] text-slate-500">
                    {item.fingerprint}
                  </div>
                  <div className="mt-1 text-[10px] text-slate-600">
                    更新于 {new Date(item.updated_at).toLocaleString()}
                  </div>
                </li>
              ))}
            </ul>
          </aside>
        )}
      </div>
      )}
        </div>
      </div>

      {showAdd && (
        <Modal title="添加主机" onClose={() => setShowAdd(false)}>
          <HostForm
            mode="add"
            onSaved={async () => {
              setShowAdd(false);
              await loadHosts();
            }}
            onCancel={() => setShowAdd(false)}
          />
        </Modal>
      )}
      {editingHost && (
        <Modal
          title={`编辑主机：${editingHost.name}`}
          onClose={() => setEditingHost(null)}
        >
          <HostForm
            key={editingHost.id}
            mode="edit"
            host={editingHost}
            onSaved={async (updated) => {
              setTabs((prev) =>
                prev.map((t) =>
                  t.host.id === updated.id ? { ...t, host: updated } : t,
                ),
              );
              setEditingHost(null);
              await loadHosts();
            }}
            onCancel={() => setEditingHost(null)}
          />
        </Modal>
      )}

      {showBatchEdit && selectedHosts.length > 1 && (
        <Modal
          title={`批量编辑主机（${selectedHosts.length} 台）`}
          onClose={() => setShowBatchEdit(false)}
        >
          <HostBatchForm
            key={selectedHosts.map((h) => h.id).join(",")}
            hosts={selectedHosts}
            onSaved={async (updated) => {
              const byId = new Map(updated.map((host) => [host.id, host]));
              setTabs((prev) =>
                prev.map((t) => {
                  const next = byId.get(t.host.id);
                  return next ? { ...t, host: next } : t;
                }),
              );
              setShowBatchEdit(false);
              setSelectedHostIds([]);
              await loadHosts();
            }}
            onCancel={() => setShowBatchEdit(false)}
          />
        </Modal>
      )}

      {contextMenu && (
        <ContextMenu
          x={contextMenu.x}
          y={contextMenu.y}
          onClose={() => setContextMenu(null)}
          items={[
            {
              label: "新建会话",
              onClick: () => createSession(contextMenu.host),
            },
            contextMenu.multi
              ? {
                  label: `批量编辑主机（${selectedHostIds.length} 台）`,
                  separatorBefore: true,
                  onClick: () => setShowBatchEdit(true),
                }
              : {
                  label: "编辑主机",
                  separatorBefore: true,
                  onClick: () => {
                    setShowAdd(false);
                    setEditingHost(contextMenu.host);
                  },
                },
            ...(contextMenu.host.managed_by === "cloud"
              ? []
              : [
                  {
                    label: "移除主机",
                    danger: true,
                    onClick: () => removeHost(contextMenu.host),
                  },
                ]),
          ]}
        />
      )}

      {prompt && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-2xl overflow-hidden rounded-xl border border-ink-600 bg-ink-900 shadow-2xl">
            <div className="flex items-center gap-3 border-b border-ink-700 bg-amber-950/30 px-5 py-3.5">
              <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-base font-bold text-amber-300">
                !
              </span>
              <div className="min-w-0">
                <div className="text-base font-medium text-amber-300">
                  {prompt.title}
                </div>
                <div className="text-[11px] text-amber-200/60">
                  {prompt.kind === "confirm"
                    ? "该命令命中高危规则，需要你确认后才会在当前主会话上执行"
                    : "请确认是否继续"}
                </div>
              </div>
            </div>
            <div className="space-y-3 px-5 py-4 text-sm">
              {prompt.kind === "confirm" && prompt.command ? (
                <>
                  <div className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
                    <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                      <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                        目标主机
                      </div>
                      <div className="truncate font-mono text-slate-200">
                        {prompt.host ?? "-"}
                      </div>
                    </div>
                    <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                      <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                        命中规则
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="rounded bg-rose-900/40 px-1.5 py-0.5 font-mono text-[10px] text-rose-300">
                          {prompt.rule_id ?? "-"}
                        </span>
                        <span className="text-slate-300">
                          {prompt.reason ?? ""}
                        </span>
                      </div>
                    </div>
                  </div>
                  <div>
                    <div className="mb-1.5 flex items-center justify-between">
                      <span className="text-xs text-slate-400">
                        即将执行的命令
                      </span>
                      <span className="rounded bg-rose-900/40 px-1.5 py-0.5 text-[10px] text-rose-300">
                        高危需确认
                      </span>
                    </div>
                    <CodeBlock
                      code={prompt.command}
                      mode="shell"
                      maxHeightClass="max-h-64"
                    />
                  </div>
                </>
              ) : (
                <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all rounded-lg border border-ink-700 bg-ink-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
                  {prompt.message}
                </pre>
              )}
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-ink-700 bg-ink-950/60 px-5 py-3">
              <button
                onClick={() => respondPrompt(false)}
                className="rounded-lg border border-ink-600 px-4 py-1.5 text-sm text-slate-300 hover:bg-ink-800"
              >
                拒绝
              </button>
              <button
                onClick={() => respondPrompt(true)}
                className="rounded-lg bg-amber-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-amber-500"
              >
                允许执行
              </button>
            </div>
          </div>
        </div>
      )}

      {pendingApprovals.length > 0 && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-2xl overflow-hidden rounded-xl border border-amber-700/60 bg-ink-900 shadow-2xl">
            <div className="flex items-center gap-3 border-b border-ink-700 bg-amber-950/30 px-5 py-3.5">
              <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-amber-500/20 text-base font-bold text-amber-300">
                !
              </span>
              <div className="min-w-0">
                <div className="text-base font-medium text-amber-300">
                  CLI / AI 请求执行高危命令
                </div>
                <div className="text-[11px] text-amber-200/60">
                  {pendingApprovals.length > 1
                    ? `共有 ${pendingApprovals.length} 条待审批，逐条处理；批准后调用方需用 approval_id 重试同一条命令`
                    : "批准后调用方需用 approval_id 重试同一条命令（5 分钟内有效，仅可使用一次）"}
                </div>
              </div>
            </div>
            <div className="space-y-3 px-5 py-4 text-sm">
              <div className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2">
                <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                  <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                    目标主机
                  </div>
                  <div className="truncate font-mono text-slate-200">
                    {pendingApprovals[0].target}
                  </div>
                </div>
                <div className="rounded-lg border border-ink-700 bg-ink-950 px-3 py-2">
                  <div className="mb-0.5 text-[10px] uppercase tracking-wide text-slate-500">
                    命中规则
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="rounded bg-rose-900/40 px-1.5 py-0.5 font-mono text-[10px] text-rose-300">
                      {pendingApprovals[0].rule_id}
                    </span>
                    <span className="text-slate-300">{pendingApprovals[0].reason}</span>
                  </div>
                </div>
              </div>
              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <span className="text-xs text-slate-400">即将执行的命令</span>
                  <span className="rounded bg-rose-900/40 px-1.5 py-0.5 text-[10px] text-rose-300">
                    高危需确认
                  </span>
                </div>
                <CodeBlock
                  code={pendingApprovals[0].command}
                  mode="shell"
                  maxHeightClass="max-h-64"
                />
              </div>
              <div className="font-mono text-[10px] text-slate-500">
                approval_id: {pendingApprovals[0].id}
              </div>
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-ink-700 bg-ink-950/60 px-5 py-3">
              <button
                disabled={approvalBusy}
                onClick={() => void respondApproval(pendingApprovals[0], false)}
                className="rounded-lg border border-ink-600 px-4 py-1.5 text-sm text-slate-300 hover:bg-ink-800 disabled:opacity-50"
              >
                拒绝
              </button>
              <button
                disabled={approvalBusy}
                onClick={() => void respondApproval(pendingApprovals[0], true)}
                className="rounded-lg bg-amber-600 px-4 py-1.5 text-sm font-medium text-white hover:bg-amber-500 disabled:opacity-50"
              >
                允许执行
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default function App() {
  return (
    <MessageCenterProvider>
      <AppContent />
    </MessageCenterProvider>
  );
}

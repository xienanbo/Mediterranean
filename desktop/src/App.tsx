import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { formatTerminalTranscript } from "./CodeBlock";
import { respondPrompt as respondPromptApi } from "./api/approvals";
import { listCloudAccounts } from "./api/cloud";
import { toErrorMessage } from "./api/errors";
import {
  execCommand,
  importSshConfig as importSshConfigApi,
  listHosts,
  listKnownHosts,
  policyRules,
  removeHost as removeHostApi,
  removeKnownHost,
} from "./api/hosts";
import { listRegistrySources } from "./api/registry";
import type {
  ExecResult,
  Host,
  KnownHost,
  PolicyRule,
  PromptEvent,
} from "./api/types";
import { providerLabel } from "./cloud/model";
import { useApprovals } from "./hooks/useApprovals";
import { useGitLabProgress } from "./hooks/useGitLabProgress";
import { useDataChanged } from "./hooks/useDataChanged";
import { useUiContext } from "./hooks/useUiContext";
import { gitLabSyncNotification } from "./lib/gitlab";
import { notifyResourcesChanged } from "./lib/resourceEvents";
import {
  MessageCenterProvider,
  MessageCenterTrigger,
  useMessageNotifier,
} from "./MessageCenter";
import { ContextMenu, Modal, useResizableSidebar } from "./Sidebar";
import { WindowControls } from "./shell/WindowControls";
import { checkForAppUpdate } from "./shell/updater";
import { ConfirmProvider, useConfirm } from "./ui/ConfirmProvider";
import { GlobalOverlayScrollbar } from "./ui/GlobalOverlayScrollbar";
import { PageLoading } from "./ui/PageLoading";
import { ApprovalModal } from "./workspace/ApprovalModal";
import { GitLabProgressToast } from "./workspace/GitLabProgressToast";
import { HostBatchForm } from "./workspace/HostForms";
import { PromptModal } from "./workspace/PromptModal";
import { useHostSelection } from "./workspace/useHostSelection";
import ResourceSidebar from "./ResourceSidebar";
import { useResourceActions } from "./workspace/useResourceActions";
import { useSessions } from "./workspace/useSessions";
import type { AddResourceKind } from "./AddCenter";
import type { EditResourceSaved, EditResourceTarget } from "./ResourceEditDialog";
import type { ResourceSelection } from "./resources";

const CloudView = lazy(() => import("./CloudView"));
const RegistryView = lazy(() => import("./RegistryView"));
const ArchitectureView = lazy(() => import("./ArchitectureView"));
const AlertsView = lazy(() => import("./AlertsView"));
const ActivityView = lazy(() => import("./ActivityView"));
const ReleaseView = lazy(() => import("./ReleaseView"));
const AddCenterDialog = lazy(() => import("./AddCenter"));
const Toolbox = lazy(() => import("./Toolbox"));
const ResourceEditDialog = lazy(() => import("./ResourceEditDialog"));
const TerminalPane = lazy(() =>
  import("./workspace/TerminalPane").then((module) => ({ default: module.TerminalPane })),
);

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

function editTargetKey(target: EditResourceTarget): string {
  switch (target.kind) {
    case "host":
      return `host:${target.host.id}`;
    case "cloud":
      return `cloud:${target.account.id}`;
    case "registry":
      return `registry:${target.source.id}`;
    case "git":
      return `git:${target.repo.id}`;
    case "gitlab":
      return `gitlab:${target.account.id}`;
    case "jenkins":
      return `jenkins:${target.server.id}`;
  }
}

type AppView = "workspace" | "architecture" | "alerts" | "activity";

function activePageIdFor(view: AppView, selection: ResourceSelection): string {
  if (view !== "workspace") return view;
  switch (selection.kind) {
    case "cloud":
      return "cloud";
    case "registry":
      return "registry";
    case "gitlab":
      return "gitlab";
    case "jenkins":
      return "jenkins";
    default:
      return "workspace";
  }
}

function AppContent() {
  const [hosts, setHosts] = useState<Host[]>([]);
  const [showAddCenter, setShowAddCenter] = useState(false);
  const [editTarget, setEditTarget] = useState<EditResourceTarget | null>(null);
  const [selection, setSelection] = useState<ResourceSelection>({ kind: "host" });
  const [view, setView] = useState<AppView>("workspace");
  const [prompt, setPrompt] = useState<PromptEvent | null>(null);
  const [rules, setRules] = useState<PolicyRule[] | null>(null);
  const [knownHosts, setKnownHosts] = useState<KnownHost[] | null>(null);
  const [showExec, setShowExec] = useState(false);
  const [showToolbox, setShowToolbox] = useState(false);
  const [execCmd, setExecCmd] = useState("");
  const [execBusy, setExecBusy] = useState(false);
  const [rightWidth, setRightWidth] = useState(() =>
    readStoredWidth(RIGHT_WIDTH_KEY, 480, RIGHT_MIN, RIGHT_MAX),
  );
  const notify = useMessageNotifier();
  const confirm = useConfirm();
  const reportError = useCallback(
    (title: string, err: unknown) => {
      const text = toErrorMessage(err);
      notify({
        level: "error",
        title,
        summary: text.slice(0, 90),
        content: text,
        page: "工作台",
        pageId: "workspace",
      });
    },
    [notify],
  );

  const {
    tabs,
    activeId,
    setActiveId,
    sessionIds,
    setSessionIds,
    terminalWriters,
    writeToTerminal,
    createSession,
    openHost,
    closeTab,
    updateHostInTabs,
    updateHostsInTabs,
    removeHostTabs,
  } = useSessions();

  const {
    selectedHostIds,
    setSelectedHostIds,
    selectedHosts,
    showBatchEdit,
    setShowBatchEdit,
    contextMenu,
    setContextMenu,
    handleSidebarHostClick,
    handleSidebarHostDoubleClick,
    handleSidebarHostContextMenu,
    startHostDragSelect,
  } = useHostSelection({ hosts, selection, setSelection, openHost, createSession });

  const { progress: gitlabProgress, clear: clearGitLabProgress } = useGitLabProgress();
  const { pendingApprovals, activeApproval, approvalBusy, respondApproval } = useApprovals(
    notify,
    reportError,
  );
  const { handleResourceAction } = useResourceActions({
    selection,
    setSelection,
    editTarget,
    setEditTarget,
    notify,
    reportError,
    clearGitLabProgress,
  });

  const activeTab = tabs.find((tab) => tab.id === activeId) ?? null;
  const activeHost = activeTab?.host ?? null;
  const activeSessionId = activeId ? sessionIds[activeId] ?? null : null;
  const hasRightPanel = (showToolbox && !!activeHost) || rules !== null || knownHosts !== null;
  const leftSidebar = useResizableSidebar(
    LEFT_WIDTH_KEY,
    288,
    hasRightPanel ? rightWidth : 0,
  );
  const leftWidth = leftSidebar.width;
  const activePageId = activePageIdFor(view, selection);
  useUiContext(activePageId);

  const loadHosts = useCallback(async () => {
    try {
      const list = await listHosts();
      setHosts(list);
      setSelectedHostIds((prev) => prev.filter((id) => list.some((host) => host.id === id)));
    } catch (err) {
      reportError("加载主机列表失败", err);
    }
  }, [reportError, setSelectedHostIds]);

  useEffect(() => {
    void loadHosts();
  }, [loadHosts]);

  useDataChanged(["cloud.assets"], () => {
    void loadHosts();
  });

  // 每次启动检测 GitHub Release 新版本，有更新则自动下载安装并重启。
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void checkForAppUpdate(notify);
    }, 1200);
    return () => window.clearTimeout(timer);
  }, [notify]);

  useEffect(() => {
    const unlisten = listen<PromptEvent>("prompt://request", (event) => {
      setPrompt(event.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    try {
      window.localStorage.setItem(RIGHT_WIDTH_KEY, String(rightWidth));
    } catch {
      /* ignore storage errors */
    }
  }, [rightWidth]);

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
      await respondPromptApi(id, approved);
    } catch (err) {
      reportError("响应确认请求失败", err);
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
    if (
      !(await confirm({
        title: "移除主机",
        message: `确定移除主机「${host.name}」？其保存的凭据也会被删除。`,
        confirmLabel: "移除",
        danger: true,
      }))
    ) {
      return;
    }
    setContextMenu(null);
    try {
      await removeHostApi(host.id);
      if (editTarget?.kind === "host" && editTarget.host.id === host.id) {
        setEditTarget(null);
      }
      removeHostTabs(host.id);
      await loadHosts();
      notifyResourcesChanged();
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
      const summary = await importSshConfigApi(null);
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
      setKnownHosts(await listKnownHosts());
    } catch (err) {
      reportError("加载已知主机失败", err);
    }
  }

  async function forgetKnownHost(item: KnownHost) {
    if (
      !(await confirm({
        title: "移除主机信任",
        message: `移除对 ${item.host}:${item.port} 的信任？下次连接会重新询问指纹。`,
        confirmLabel: "移除",
        danger: true,
      }))
    ) {
      return;
    }
    try {
      await removeKnownHost(item.host, item.port);
      setKnownHosts(await listKnownHosts());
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
      setRules(await policyRules());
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
      const res: ExecResult = await execCommand({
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
        // eslint-disable-next-line no-control-regex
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
      const message = toErrorMessage(err);
      if (targetTabId) {
        writeToTerminal(targetTabId, `\r\n\x1b[31m$ ${command}\r\n${message}\x1b[0m\r\n`);
      } else {
        reportError("快速执行失败", message);
      }
    } finally {
      setExecBusy(false);
    }
  }

  async function navigatePage(pageId: string) {
    if (pageId === "workspace") {
      setView("workspace");
      return;
    }
    if (pageId === "architecture" || pageId === "alerts" || pageId === "activity") {
      setView(pageId);
      return;
    }
    if (pageId === "cloud") {
      setView("workspace");
      try {
        const list = await listCloudAccounts();
        if (list[0]) {
          setSelection({
            kind: "cloud",
            accountId: list[0].id,
            resourceType: null,
            itemKey: null,
          });
        }
      } catch {
        /* ignore */
      }
      return;
    }
    if (pageId === "registry") {
      setView("workspace");
      try {
        const list = await listRegistrySources();
        if (list[0]) {
          setSelection({ kind: "registry", sourceId: list[0].id, page: "services" });
        }
      } catch {
        /* ignore */
      }
      return;
    }
    if (pageId === "gitlab" || pageId === "release") {
      setView("workspace");
      setSelection({ kind: "gitlab", repoId: null });
      return;
    }
    if (pageId === "jenkins") {
      setView("workspace");
      setSelection({ kind: "jenkins", groupKey: null, jobId: null });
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
        <MessageCenterTrigger onNavigatePage={navigatePage} />
        <WindowControls />
      </header>

      <div className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
        {view === "architecture" ? (
          <Suspense fallback={<PageLoading />}>
            <ArchitectureView />
          </Suspense>
        ) : view === "alerts" ? (
          <Suspense fallback={<PageLoading />}>
            <AlertsView />
          </Suspense>
        ) : view === "activity" ? (
          <Suspense fallback={<PageLoading />}>
            <ActivityView />
          </Suspense>
        ) : (
          <div className="flex min-h-0 min-w-0 flex-1 overflow-hidden">
            <ResourceSidebar
              width={leftWidth}
              onResizeStart={leftSidebar.startResize}
              selection={selection}
              onSelect={setSelection}
              onOpenAddCenter={() => setShowAddCenter(true)}
              onResourceAction={(action, target) =>
                void handleResourceAction(action, target)
              }
              hosts={hosts}
              tabs={tabs}
              activeHostId={activeHost?.id ?? null}
              selectedHostIds={selectedHostIds}
              onSelectHostGroup={() => setSelection({ kind: "host" })}
              onHostClick={handleSidebarHostClick}
              onHostDoubleClick={handleSidebarHostDoubleClick}
              onHostMouseDown={startHostDragSelect}
              onHostContextMenu={handleSidebarHostContextMenu}
              onClearHostSelection={() => setSelectedHostIds([])}
              onRefreshHosts={() => void loadHosts()}
              onImportSsh={() => void importSshConfig()}
            />
            <div
              className={
                selection.kind === "host"
                  ? "flex min-h-0 min-w-0 flex-1"
                  : "hidden"
              }
            >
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
                        <Suspense
                          fallback={
                            <div className="p-4 text-xs text-slate-500">加载终端…</div>
                          }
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
                        </Suspense>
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
            <Suspense fallback={<PageLoading />}>
              <Toolbox
                key={activeId ?? activeHost.id}
                host={activeHost}
                sessionId={activeSessionId}
                onTerminalOutput={(text) => {
                  if (activeId) writeToTerminal(activeId, text);
                }}
                onClose={() => setShowToolbox(false)}
              />
            </Suspense>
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
            {selection.kind === "cloud" && (
              <Suspense fallback={<PageLoading />}>
              <CloudView
                accountId={selection.accountId}
                resourceType={selection.resourceType}
                selectedItemKey={selection.itemKey}
                onSelectItem={(type, key) =>
                  setSelection({
                    kind: "cloud",
                    accountId: selection.accountId,
                    resourceType: type,
                    itemKey: key,
                  })
                }
              />
              </Suspense>
            )}
            {selection.kind === "registry" && (
              <Suspense fallback={<PageLoading />}>
                <RegistryView sourceId={selection.sourceId} page={selection.page} />
              </Suspense>
            )}
            {selection.kind === "gitlab" && (
              <Suspense fallback={<PageLoading />}>
                <ReleaseView mode="gitlab" selectedRepoId={selection.repoId} />
              </Suspense>
            )}
            {selection.kind === "jenkins" && (
              <Suspense fallback={<PageLoading />}>
                <ReleaseView
                  mode="jenkins"
                  selectedGroupKey={selection.groupKey}
                  selectedJobId={selection.jobId}
                  onSelectJob={(jobId, groupKey) =>
                    setSelection({ kind: "jenkins", groupKey, jobId })
                  }
                />
              </Suspense>
            )}
          </div>
        )}
      </div>

      {gitlabProgress && <GitLabProgressToast progress={gitlabProgress} />}

      {showAddCenter && (
        <Suspense fallback={null}>
          <AddCenterDialog
            onClose={() => setShowAddCenter(false)}
            onCreated={async (kind: AddResourceKind) => {
              notifyResourcesChanged();
              if (kind === "host") {
                await loadHosts();
              }
            }}
          />
        </Suspense>
      )}

      {editTarget && (
        <Suspense fallback={null}>
        <ResourceEditDialog
          key={editTargetKey(editTarget)}
          target={editTarget}
          onClose={() => setEditTarget(null)}
          onSaved={async (result: EditResourceSaved) => {
            setEditTarget(null);
            if (result.kind === "host") {
              const updated = result.value;
              updateHostInTabs(updated);
              await loadHosts();
              notifyResourcesChanged();
              notify({
                level: "success",
                title: "已更新主机",
                summary: `「${updated.name}」${updated.username}@${updated.address}:${updated.port}`,
                page: "工作台",
                pageId: "workspace",
              });
            } else if (result.kind === "cloud") {
              const updated = result.value;
              notify({
                level: "success",
                title: "已更新云账号",
                summary: `「${updated.name}」（${providerLabel(updated.provider)}）`,
                page: "云平台",
                pageId: "cloud",
              });
              notifyResourcesChanged();
            } else if (result.kind === "registry") {
              const updated = result.value;
              notify({
                level: "success",
                title: "已更新注册中心",
                summary: `「${updated.name}」（${updated.provider}）`,
                page: "注册配置中心",
                pageId: "registry",
              });
              notifyResourcesChanged();
            } else if (result.kind === "git") {
              const updated = result.value;
              notify({
                level: "success",
                title: "已更新仓库",
                summary: `「${updated.name}」`,
                page: "GitLab",
                pageId: "gitlab",
              });
              notifyResourcesChanged();
            } else if (result.kind === "gitlab") {
              const updated = result.value;
              if (result.syncError) {
                notify({
                  level: "warning",
                  title: "GitLab 账号已更新，但项目同步失败",
                  summary: `「${updated.name}」已保存，同步失败：${result.syncError.slice(0, 80)}`,
                  content: `GitLab 账号「${updated.name}」已更新，但同步项目失败：\n${result.syncError}`,
                  page: "GitLab",
                  pageId: "gitlab",
                  key: `gitlab-edit-${updated.id}`,
                });
              } else if (result.sync) {
                const notification = gitLabSyncNotification(result.sync);
                notify({
                  ...notification,
                  title:
                    result.sync.failed.length > 0
                      ? "GitLab 账号已更新（部分项目失败）"
                      : "GitLab 账号已更新",
                  page: "GitLab",
                  pageId: "gitlab",
                  key: `gitlab-edit-${updated.id}`,
                });
              } else {
                notify({
                  level: "success",
                  title: "已更新 GitLab 账号",
                  summary: `「${updated.name}」${updated.url}`,
                  page: "GitLab",
                  pageId: "gitlab",
                });
              }
              notifyResourcesChanged();
            } else if (result.kind === "jenkins") {
              const updated = result.value;
              notify({
                level: "success",
                title: "已更新 Jenkins 服务器",
                summary: `「${updated.name}」${updated.url}`,
                page: "Jenkins",
                pageId: "jenkins",
              });
              notifyResourcesChanged();
            }
          }}
        />
        </Suspense>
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
              updateHostsInTabs(updated);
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
                    setEditTarget({ kind: "host", host: contextMenu.host });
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

      {prompt && <PromptModal prompt={prompt} onRespond={respondPrompt} />}

      {activeApproval && (
        <ApprovalModal
          activeApproval={activeApproval}
          pendingCount={pendingApprovals.length}
          busy={approvalBusy}
          onRespond={respondApproval}
        />
      )}
    </div>
  );
}

export default function App() {
  return (
    <MessageCenterProvider>
      <ConfirmProvider>
        <GlobalOverlayScrollbar />
        <AppContent />
      </ConfirmProvider>
    </MessageCenterProvider>
  );
}

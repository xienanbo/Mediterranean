import { useCallback, useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import Toolbox from "./Toolbox";
import CodeBlock, { formatTerminalTranscript } from "./CodeBlock";
import CloudView from "./CloudView";
import AssetView from "./AssetView";
import RegistryView from "./RegistryView";
import ArchitectureView from "./ArchitectureView";
import AlertsView from "./AlertsView";

interface HostAuth {
  type: "password" | "private_key";
  secret_ref?: string;
  path?: string;
  passphrase_ref?: string | null;
}

interface Host {
  id: string;
  name: string;
  address: string;
  port: number;
  username: string;
  auth?: HostAuth;
  tags: string[];
}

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
}

const LEFT_MIN = 200;
const LEFT_MAX = 480;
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

type ShellEvent =
  | { type: "data"; data: string }
  | { type: "closed"; reason: string };

function parseTags(raw: string): string[] {
  return raw
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);
}

function HostForm({
  mode,
  host,
  onSaved,
  onCancel,
}: {
  mode: "add" | "edit";
  host?: Host;
  onSaved: (host: Host) => void | Promise<void>;
  onCancel: () => void;
}) {
  const isEdit = mode === "edit";
  const currentAuthType = host?.auth?.type;
  const [name, setName] = useState(host?.name ?? "");
  const [address, setAddress] = useState(host?.address ?? "");
  const [port, setPort] = useState(String(host?.port ?? 22));
  const [username, setUsername] = useState(host?.username ?? "root");
  const [password, setPassword] = useState("");
  const [identityFile, setIdentityFile] = useState(
    host?.auth?.type === "private_key" ? host.auth.path ?? "" : "",
  );
  const [passphrase, setPassphrase] = useState("");
  const [tags, setTags] = useState(host?.tags.join(", ") ?? "");
  const [error, setError] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<string | null>(null);
  const [testError, setTestError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [busy, setBusy] = useState(false);

  function credentialPayload():
    | { password: string | null; identityFile: string | null; passphrase: string | null }
    | string {
    const pwd = password.trim();
    const key = identityFile.trim();
    if (isEdit) {
      // Entering a password switches the host to password auth; leaving both
      // credential fields untouched keeps the stored credential.
      if (pwd) {
        return { password: pwd, identityFile: null, passphrase: null };
      }
      return {
        password: null,
        identityFile: key ? key : null,
        passphrase: passphrase ? passphrase : null,
      };
    }
    if (pwd && key) return "密码与私钥路径二选一";
    if (!pwd && !key) return "请填写密码或私钥路径";
    return {
      password: pwd || null,
      identityFile: key || null,
      passphrase: key && passphrase ? passphrase : null,
    };
  }

  async function testConnection() {
    setTestError(null);
    setTestResult(null);
    const cred = credentialPayload();
    if (typeof cred === "string") {
      setTestError(cred);
      return;
    }
    setTesting(true);
    try {
      const fingerprint = await invoke<string>("test_host_draft", {
        existingId: isEdit && host ? host.id : null,
        address,
        port: Number(port),
        username,
        password: cred.password,
        identityFile: cred.identityFile,
        passphrase: cred.passphrase,
      });
      setTestResult(fingerprint);
    } catch (err) {
      setTestError(String(err));
    } finally {
      setTesting(false);
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    const cred = credentialPayload();
    if (typeof cred === "string") {
      setError(cred);
      return;
    }
    setBusy(true);
    try {
      let saved: Host;
      if (isEdit && host) {
        saved = await invoke<Host>("update_host", {
          hostRef: host.id,
          name,
          address,
          port: Number(port),
          username,
          password: cred.password,
          identityFile: cred.identityFile,
          passphrase: cred.passphrase,
          tags: parseTags(tags),
        });
      } else {
        saved = await invoke<Host>("add_host", {
          name,
          address,
          port: Number(port),
          username,
          password: cred.password,
          identityFile: cred.identityFile,
          passphrase: cred.passphrase,
          tags: parseTags(tags),
        });
      }
      await onSaved(saved);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const input =
    "w-full rounded bg-ink-800 border border-ink-600 px-2 py-1.5 text-sm outline-none focus:border-sky-500";
  const passwordPlaceholder = isEdit
    ? currentAuthType === "password"
      ? "当前为密码认证；留空保持不变，输入则更换密码"
      : "输入密码可切换为密码认证（留空保持私钥认证）"
    : "密码（加密存储）";
  const keyPlaceholder = isEdit
    ? "私钥路径"
    : "或私钥路径（二选一）";

  return (
    <form
      onSubmit={submit}
      className="space-y-2 rounded border border-ink-700 bg-ink-900 p-3 text-sm"
    >
      <div className="font-medium text-sky-400">
        {isEdit ? `编辑主机：${host?.name ?? ""}` : "添加主机"}
      </div>
      <input
        className={input}
        placeholder="名称（唯一）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <div className="flex gap-2">
        <input
          className={input}
          placeholder="地址 IP / 域名"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          required
        />
        <input
          className={`${input} w-20`}
          placeholder="端口"
          value={port}
          onChange={(e) => setPort(e.target.value)}
          required
        />
      </div>
      <input
        className={input}
        placeholder="用户名"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
        required
      />
      {isEdit && currentAuthType && (
        <div className="text-[11px] text-slate-500">
          当前认证：{currentAuthType === "password" ? "密码" : "私钥"}
        </div>
      )}
      <input
        className={input}
        type="password"
        placeholder={passwordPlaceholder}
        value={password}
        onChange={(e) => setPassword(e.target.value)}
      />
      <input
        className={input}
        placeholder={keyPlaceholder}
        value={identityFile}
        onChange={(e) => setIdentityFile(e.target.value)}
      />
      <input
        className={input}
        type="password"
        placeholder="私钥口令（可选；编辑时留空保持不变）"
        value={passphrase}
        onChange={(e) => setPassphrase(e.target.value)}
      />
      <input
        className={input}
        placeholder="标签，逗号分隔（如 prod,web）"
        value={tags}
        onChange={(e) => setTags(e.target.value)}
      />
      {testError && (
        <div className="rounded border border-rose-800 bg-rose-950/40 px-2 py-1 text-xs text-rose-300 break-all whitespace-pre-wrap">
          连接失败：{testError}
        </div>
      )}
      {testResult && (
        <div className="rounded border border-emerald-800 bg-emerald-950/40 px-2 py-1 text-xs text-emerald-300 break-all">
          连接成功 · 主机指纹：{testResult}
        </div>
      )}
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
      <div className="flex items-center justify-between gap-2 pt-1">
        <button
          type="button"
          onClick={testConnection}
          disabled={testing || busy}
          className="rounded border border-sky-600 px-3 py-1 text-sky-300 hover:bg-ink-800 disabled:opacity-50"
        >
          {testing ? "测试中…" : "测试连接"}
        </button>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="rounded border border-ink-600 px-3 py-1 text-slate-300 hover:bg-ink-800"
          >
            取消
          </button>
          <button
            type="submit"
            disabled={busy || testing}
            className="rounded bg-sky-600 px-3 py-1 text-white hover:bg-sky-500 disabled:opacity-50"
          >
            {busy ? "保存中…" : "保存"}
          </button>
        </div>
      </div>
    </form>
  );
}

/** One persistent SSH terminal session. Stays alive while its tab is open. */
function TerminalPane({
  host,
  active,
  onSessionId,
  registerWriter,
}: {
  host: Host;
  active: boolean;
  onSessionId?: (sessionId: string | null) => void;
  registerWriter?: (writer: ((data: string) => void) | null) => void;
}) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const termRef = useRef<Terminal | null>(null);
  const sessionRef = useRef<string | null>(null);
  const activeRef = useRef(active);
  activeRef.current = active;
  const onSessionIdRef = useRef(onSessionId);
  onSessionIdRef.current = onSessionId;
  const registerWriterRef = useRef(registerWriter);
  registerWriterRef.current = registerWriter;

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    let disposed = false;
    const term = new Terminal({
      cursorBlink: true,
      fontSize: 13,
      fontFamily: 'Consolas, "Cascadia Mono", "Cascadia Code", monospace',
      theme: {
        background: "#0b0f14",
        foreground: "#d7e0ea",
        cursor: "#38bdf8",
        selectionBackground: "#1f3a52",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.loadAddon(new WebLinksAddon());
    term.open(el);
    fit.fit();
    fitRef.current = fit;
    termRef.current = term;
    registerWriterRef.current?.((data: string) => {
      try {
        term.write(data);
      } catch {
        /* terminal disposed */
      }
    });

    const channel = new Channel<ShellEvent>();
    const pendingInput: string[] = [];
    let sessionId: string | null = null;

    channel.onmessage = (msg) => {
      if (msg.type === "data") {
        term.write(msg.data);
      } else {
        term.writeln(`\r\n\x1b[31m[连接已关闭] ${msg.reason}\x1b[0m`);
      }
    };

    term.onData((data) => {
      if (sessionId) {
        invoke("write_session", { sessionId, data }).catch(() => {});
      } else {
        pendingInput.push(data);
      }
    });

    term.onResize(({ cols, rows }) => {
      if (sessionId) {
        invoke("resize_session", { sessionId, cols, rows }).catch(() => {});
      }
    });

    let resizeRaf = 0;
    const scheduleFit = () => {
      if (!activeRef.current) return;
      cancelAnimationFrame(resizeRaf);
      resizeRaf = requestAnimationFrame(() => {
        try {
          fit.fit();
        } catch {
          /* container not laid out */
        }
      });
    };
    const resizeObserver = new ResizeObserver(scheduleFit);
    resizeObserver.observe(el);
    window.addEventListener("resize", scheduleFit);

    term.writeln(
      `\x1b[36m正在连接 ${host.username}@${host.address}:${host.port} …\x1b[0m`,
    );

    invoke<string>("open_shell", {
      hostId: host.id,
      cols: term.cols,
      rows: term.rows,
      onEvent: channel,
    })
      .then((id) => {
        if (disposed) {
          invoke("close_session", { sessionId: id }).catch(() => {});
          return;
        }
        sessionId = id;
        sessionRef.current = id;
        onSessionIdRef.current?.(id);
        for (const d of pendingInput.splice(0)) {
          invoke("write_session", { sessionId: id, data: d }).catch(() => {});
        }
      })
      .catch((err) => {
        term.writeln(`\r\n\x1b[31m连接失败：${String(err)}\x1b[0m`);
      });

    return () => {
      disposed = true;
      onSessionIdRef.current?.(null);
      registerWriterRef.current?.(null);
      cancelAnimationFrame(resizeRaf);
      resizeObserver.disconnect();
      window.removeEventListener("resize", scheduleFit);
      const id = sessionRef.current;
      if (id) {
        invoke("close_session", { sessionId: id }).catch(() => {});
        sessionRef.current = null;
      }
      fitRef.current = null;
      termRef.current = null;
      term.dispose();
    };
    // host identity is fixed for the lifetime of a tab
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [host.id]);

  useEffect(() => {
    if (!active) return;
    const raf = requestAnimationFrame(() => {
      const fit = fitRef.current;
      const term = termRef.current;
      if (!fit || !term) return;
      try {
        fit.fit();
        const id = sessionRef.current;
        if (id) {
          invoke("resize_session", {
            sessionId: id,
            cols: term.cols,
            rows: term.rows,
          }).catch(() => {});
        }
        term.focus();
      } catch {
        /* ignore */
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [active]);

  return <div ref={containerRef} className="terminal-host" />;
}

function App() {
  const [hosts, setHosts] = useState<Host[]>([]);
  const [tabs, setTabs] = useState<SessionTab[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [showAdd, setShowAdd] = useState(false);
  const [editingHost, setEditingHost] = useState<Host | null>(null);
  const [contextMenu, setContextMenu] = useState<HostContextMenu | null>(null);
  const [view, setView] = useState<
    "workspace" | "cloud" | "assets" | "registry" | "architecture" | "alerts"
  >("workspace");
  const [prompt, setPrompt] = useState<PromptEvent | null>(null);
  const [rules, setRules] = useState<PolicyRule[] | null>(null);
  const [knownHosts, setKnownHosts] = useState<KnownHost[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [showExec, setShowExec] = useState(false);
  const [showToolbox, setShowToolbox] = useState(false);
  const [sessionIds, setSessionIds] = useState<Record<string, string | null>>({});
  const [execCmd, setExecCmd] = useState("");
  const [execBusy, setExecBusy] = useState(false);
  const [leftWidth, setLeftWidth] = useState(() =>
    readStoredWidth(LEFT_WIDTH_KEY, 288, LEFT_MIN, LEFT_MAX),
  );
  const [rightWidth, setRightWidth] = useState(() =>
    readStoredWidth(RIGHT_WIDTH_KEY, 480, RIGHT_MIN, RIGHT_MAX),
  );
  const terminalWriters = useRef<Record<string, (data: string) => void>>({});
  const hostClickTimer = useRef<number | null>(null);

  const activeTab = tabs.find((tab) => tab.id === activeId) ?? null;
  const activeHost = activeTab?.host ?? null;
  const activeSessionId = activeId ? sessionIds[activeId] ?? null : null;
  const hasRightPanel = (showToolbox && !!activeHost) || rules !== null || knownHosts !== null;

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
    } catch (err) {
      setError(String(err));
    }
  }, []);

  useEffect(() => {
    loadHosts();
  }, [loadHosts]);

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
      window.localStorage.setItem(LEFT_WIDTH_KEY, String(leftWidth));
      window.localStorage.setItem(RIGHT_WIDTH_KEY, String(rightWidth));
    } catch {
      /* ignore storage errors */
    }
  }, [leftWidth, rightWidth]);

  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [contextMenu]);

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

  function startResize(side: "left" | "right", event: React.MouseEvent) {
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = side === "left" ? leftWidth : rightWidth;
    const otherWidth = side === "left" ? rightWidth : leftWidth;
    const rightReserved = side === "left" ? (hasRightPanel ? otherWidth : 0) : otherWidth;
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    const onMove = (moveEvent: MouseEvent) => {
      const delta = moveEvent.clientX - startX;
      if (side === "left") {
        const maxAllowed = Math.min(
          LEFT_MAX,
          Math.max(LEFT_MIN, window.innerWidth - rightReserved - MAIN_MIN),
        );
        setLeftWidth(Math.min(maxAllowed, Math.max(LEFT_MIN, startWidth + delta)));
      } else {
        const maxAllowed = Math.min(
          RIGHT_MAX,
          Math.max(RIGHT_MIN, window.innerWidth - otherWidth - MAIN_MIN),
        );
        setRightWidth(Math.min(maxAllowed, Math.max(RIGHT_MIN, startWidth - delta)));
      }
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
      setError(String(err));
    }
  }

  async function removeHost(host: Host) {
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
    } catch (err) {
      setError(String(err));
    }
  }

  async function importSshConfig() {
    setError(null);
    setNotice(null);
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
      setNotice(lines.join("\n"));
      await loadHosts();
    } catch (err) {
      setError(String(err));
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
      setError(String(err));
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
    } catch (err) {
      setError(String(err));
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
      setError(String(err));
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
        setError(transcript.replace(/\x1b\[[0-9;]*m/g, ""));
      }
      setExecCmd("");
    } catch (err) {
      const message = String(err);
      if (targetTabId) {
        writeToTerminal(targetTabId, `\r\n\x1b[31m$ ${command}\r\n${message}\x1b[0m\r\n`);
      } else {
        setError(message);
      }
    } finally {
      setExecBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col bg-ink-950 text-slate-200">
      <header className="flex items-center justify-between border-b border-ink-700 bg-ink-900 px-4 py-2">
        <div className="flex items-center gap-3">
          <span className="text-base font-semibold tracking-wide text-sky-400">
            Mediterranean
          </span>
          <span className="text-xs text-slate-500">v0.7.0</span>
          <nav className="ml-3 flex items-center gap-1 text-xs">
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
              onClick={() => setView("assets")}
              className={`rounded px-2.5 py-1 ${
                view === "assets"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              主机资产
            </button>
            <button
              onClick={() => setView("registry")}
              className={`rounded px-2.5 py-1 ${
                view === "registry"
                  ? "bg-ink-700 text-sky-300"
                  : "text-slate-400 hover:bg-ink-800"
              }`}
            >
              注册中心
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
          </nav>
        </div>
        <div className="flex items-center gap-2 text-xs">
          <button
            onClick={openKnownHosts}
            className={`rounded border px-2.5 py-1 ${
              knownHosts !== null
                ? "border-sky-500 bg-ink-800 text-sky-300"
                : "border-ink-600 text-slate-300 hover:bg-ink-800"
            }`}
          >
            已知主机
          </button>
          <button
            onClick={toggleRules}
            className={`rounded border px-2.5 py-1 ${
              rules !== null
                ? "border-sky-500 bg-ink-800 text-sky-300"
                : "border-ink-600 text-slate-300 hover:bg-ink-800"
            }`}
          >
            策略规则
          </button>
        </div>
      </header>

      {error && (
        <div className="flex items-center justify-between bg-rose-900/40 px-4 py-1.5 text-xs text-rose-300">
          <span className="break-all whitespace-pre-wrap">{error}</span>
          <button onClick={() => setError(null)} className="ml-4 shrink-0 underline">
            关闭
          </button>
        </div>
      )}
      {notice && (
        <div className="flex items-start justify-between bg-sky-900/30 px-4 py-1.5 text-xs text-sky-200">
          <span className="whitespace-pre-wrap">{notice}</span>
          <button onClick={() => setNotice(null)} className="ml-4 shrink-0 underline">
            关闭
          </button>
        </div>
      )}

      {view === "cloud" ? (
        <CloudView />
      ) : view === "assets" ? (
        <AssetView />
      ) : view === "registry" ? (
        <RegistryView />
      ) : view === "architecture" ? (
        <ArchitectureView />
      ) : view === "alerts" ? (
        <AlertsView />
      ) : (
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <aside
          className="flex shrink-0 flex-col border-r border-ink-700 bg-ink-900"
          style={{ width: leftWidth }}
        >
          <div className="flex items-center justify-between px-3 py-2 text-sm">
            <span className="font-medium text-slate-300">主机</span>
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
                  setShowAdd((v) => !v);
                }}
                className="rounded bg-sky-600 px-2 py-1 text-xs text-white hover:bg-sky-500"
              >
                {showAdd ? "收起" : "+ 添加"}
              </button>
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
            {showAdd && (
              <div className="mb-2">
                <HostForm
                  mode="add"
                  onSaved={async () => {
                    setShowAdd(false);
                    await loadHosts();
                  }}
                  onCancel={() => setShowAdd(false)}
                />
              </div>
            )}
            {editingHost && (
              <div className="mb-2">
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
              </div>
            )}
            {hosts.length === 0 && !showAdd && (
              <div className="px-2 py-6 text-center text-xs text-slate-500">
                还没有主机，点击「+ 添加」或「导入配置」录入。
              </div>
            )}
            <ul className="space-y-1.5">
              {hosts.map((host) => {
                const hostTabs = tabs.filter((t) => t.host.id === host.id);
                const active = activeHost?.id === host.id;
                const open = hostTabs.length > 0;
                return (
                  <li
                    key={host.id}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      setContextMenu({
                        host,
                        x: Math.min(event.clientX, Math.max(8, window.innerWidth - 188)),
                        y: Math.min(event.clientY, Math.max(8, window.innerHeight - 132)),
                      });
                    }}
                    className={`group rounded border px-2.5 py-2 text-xs ${
                      active
                        ? "border-sky-500 bg-ink-800"
                        : "border-ink-700 bg-ink-900 hover:border-ink-600 hover:bg-ink-800/60"
                    }`}
                  >
                    <button
                      className="w-full min-w-0 text-left"
                      onClick={(event) => {
                        if (event.detail === 1) queueHostClick(host);
                        else cancelQueuedHostClick();
                      }}
                      onDoubleClick={(event) => {
                        event.preventDefault();
                        cancelQueuedHostClick();
                        createSession(host);
                      }}
                      title="单击切换已有会话，双击打开新会话；右键编辑/移除"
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
                      <div className="truncate text-slate-500">
                        {host.username}@{host.address}:{host.port}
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
          </div>
        </aside>

        <div
          role="separator"
          aria-orientation="vertical"
          title="拖动调整左侧主机栏宽度"
          onMouseDown={(event) => startResize("left", event)}
          className="w-1 shrink-0 cursor-col-resize bg-ink-800/80 transition-colors hover:bg-sky-500/70 active:bg-sky-500"
        />

        <main className="relative z-0 flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          {tabs.length > 0 ? (
            <>
              <div className="flex items-center gap-1 overflow-x-auto border-b border-ink-700 bg-ink-900 px-2 pt-1.5 text-xs">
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
              </div>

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
            onMouseDown={(event) => startResize("right", event)}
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

      {contextMenu && (
        <div
          className="fixed z-[60] w-44 overflow-hidden rounded-lg border border-ink-600 bg-ink-900 py-1 text-xs shadow-2xl"
          style={{ left: contextMenu.x, top: contextMenu.y }}
          onMouseDown={(event) => event.stopPropagation()}
          onContextMenu={(event) => event.preventDefault()}
        >
          <button
            className="flex w-full items-center px-3 py-1.5 text-left text-slate-300 hover:bg-ink-800"
            onClick={() => {
              const host = contextMenu.host;
              setContextMenu(null);
              createSession(host);
            }}
          >
            新建会话
          </button>
          <div className="my-1 border-t border-ink-700" />
          <button
            className="flex w-full items-center px-3 py-1.5 text-left text-slate-300 hover:bg-ink-800"
            onClick={() => {
              const host = contextMenu.host;
              setContextMenu(null);
              setShowAdd(false);
              setEditingHost(host);
            }}
          >
            编辑主机
          </button>
          <button
            className="flex w-full items-center px-3 py-1.5 text-left text-rose-400 hover:bg-rose-950/40"
            onClick={() => removeHost(contextMenu.host)}
          >
            移除主机
          </button>
        </div>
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
    </div>
  );
}

export default App;

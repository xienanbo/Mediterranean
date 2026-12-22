import { useEffect, useRef } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import type { Host } from "./types";

type ShellEvent =
  | { type: "data"; data: string }
  | { type: "closed"; reason: string };

/** One persistent SSH terminal session. Stays alive while its tab is open. */
export function TerminalPane({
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

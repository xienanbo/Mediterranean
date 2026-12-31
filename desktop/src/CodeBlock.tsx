import React, { useMemo } from "react";

const ANSI_COLORS = [
  "#0b0f14",
  "#f87171",
  "#4ade80",
  "#fbbf24",
  "#60a5fa",
  "#c084fc",
  "#22d3ee",
  "#d7e0ea",
  "#64748b",
  "#fca5a5",
  "#86efac",
  "#fde68a",
  "#93c5fd",
  "#d8b4fe",
  "#67e8f9",
  "#ffffff",
];

interface AnsiStyle {
  fg?: string;
  bg?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
}

function ansi256(n: number): string {
  if (n < 16) return ANSI_COLORS[Math.max(0, n)];
  if (n < 232) {
    const idx = n - 16;
    const r = Math.floor(idx / 36) * 51;
    const g = Math.floor((idx % 36) / 6) * 51;
    const b = (idx % 6) * 51;
    return `rgb(${r}, ${g}, ${b})`;
  }
  const v = 8 + (n - 232) * 10;
  return `rgb(${v}, ${v}, ${v})`;
}

function applySgr(style: AnsiStyle, params: number[]): AnsiStyle {
  let next: AnsiStyle = { ...style };
  if (params.length === 0) params = [0];
  for (let i = 0; i < params.length; i += 1) {
    const code = params[i];
    if (code === 0) {
      next = {};
    } else if (code === 1) {
      next.bold = true;
    } else if (code === 2) {
      next.dim = true;
    } else if (code === 3) {
      next.italic = true;
    } else if (code === 4) {
      next.underline = true;
    } else if (code === 7) {
      next.inverse = true;
    } else if (code === 22) {
      next.bold = false;
      next.dim = false;
    } else if (code === 23) {
      next.italic = false;
    } else if (code === 24) {
      next.underline = false;
    } else if (code === 27) {
      next.inverse = false;
    } else if (code >= 30 && code <= 37) {
      next.fg = ANSI_COLORS[code - 30];
    } else if (code === 39) {
      next.fg = undefined;
    } else if (code >= 40 && code <= 47) {
      next.bg = ANSI_COLORS[code - 40];
    } else if (code === 49) {
      next.bg = undefined;
    } else if (code >= 90 && code <= 97) {
      next.fg = ANSI_COLORS[code - 90 + 8];
    } else if (code >= 100 && code <= 107) {
      next.bg = ANSI_COLORS[code - 100 + 8];
    } else if (code === 38 || code === 48) {
      const isFg = code === 38;
      const mode = params[i + 1];
      if (mode === 5 && i + 2 < params.length) {
        const color = ansi256(params[i + 2]);
        if (isFg) next.fg = color;
        else next.bg = color;
        i += 2;
      } else if (mode === 2 && i + 4 < params.length) {
        const color = `rgb(${params[i + 2]}, ${params[i + 3]}, ${params[i + 4]})`;
        if (isFg) next.fg = color;
        else next.bg = color;
        i += 4;
      }
    }
  }
  return next;
}

function styleToCss(style: AnsiStyle): React.CSSProperties | undefined {
  const css: React.CSSProperties = {};
  const fg = style.inverse ? style.bg ?? "#0b0f14" : style.fg;
  const bg = style.inverse ? style.fg ?? "#d7e0ea" : style.bg;
  if (fg) css.color = fg;
  if (bg) css.backgroundColor = bg;
  if (style.bold) css.fontWeight = 600;
  if (style.dim) css.opacity = 0.65;
  if (style.italic) css.fontStyle = "italic";
  if (style.underline) css.textDecoration = "underline";
  return Object.keys(css).length > 0 ? css : undefined;
}

function normalizeControlChars(input: string): string {
  return input
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "")
    // eslint-disable-next-line no-control-regex
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001a]/g, "");
}

function renderAnsi(input: string): React.ReactNode[] {
  const text = normalizeControlChars(input);
  const nodes: React.ReactNode[] = [];
  let style: AnsiStyle = {};
  let buffer = "";
  let key = 0;

  const flush = () => {
    if (!buffer) return;
    const css = styleToCss(style);
    if (css) {
      nodes.push(
        <span key={key++} style={css}>
          {buffer}
        </span>,
      );
    } else {
      nodes.push(<React.Fragment key={key++}>{buffer}</React.Fragment>);
    }
    buffer = "";
  };

  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "\x1b") {
      const next = text[i + 1];
      if (next === "[") {
        let j = i + 2;
        while (j < text.length && !(text[j] >= "@" && text[j] <= "~")) j += 1;
        if (j >= text.length) {
          i = text.length;
          break;
        }
        const final = text[j];
        const paramsRaw = text.slice(i + 2, j);
        if (final === "m") {
          const params = paramsRaw === "" ? [0] : paramsRaw.split(";").map((p) => Number(p) || 0);
          flush();
          style = applySgr(style, params);
        }
        i = j + 1;
        continue;
      }
      if (next === "]") {
        // OSC sequence: skip until BEL or ST
        let j = i + 2;
        while (j < text.length) {
          if (text[j] === "\x07") {
            j += 1;
            break;
          }
          if (text[j] === "\x1b" && text[j + 1] === "\\") {
            j += 2;
            break;
          }
          j += 1;
        }
        i = j;
        continue;
      }
      i += 1;
      continue;
    }
    buffer += ch;
    i += 1;
  }
  flush();
  return nodes;
}

const COMMAND_START_CHARS = new Set([";", "|", "&", "(", ")"]);
const OPERATORS = new Set([";", "|", "&", "(", ")", "<", ">"]);

function highlightShell(code: string): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  let i = 0;
  let key = 0;
  let atCommandStart = true;

  const push = (text: string, cls: string) => {
    if (!text) return;
    if (!cls) {
      nodes.push(<React.Fragment key={key++}>{text}</React.Fragment>);
    } else {
      nodes.push(
        <span key={key++} className={cls}>
          {text}
        </span>,
      );
    }
  };

  while (i < code.length) {
    const ch = code[i];
    if (ch === "\n") {
      push("\n", "");
      i += 1;
      atCommandStart = true;
      continue;
    }
    if (ch === " " || ch === "\t") {
      let j = i;
      while (j < code.length && (code[j] === " " || code[j] === "\t")) j += 1;
      push(code.slice(i, j), "");
      i = j;
      continue;
    }
    if (ch === "#" && (i === 0 || /\s/.test(code[i - 1]) || atCommandStart)) {
      let j = code.indexOf("\n", i);
      if (j < 0) j = code.length;
      push(code.slice(i, j), "italic text-slate-500");
      i = j;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === "`") {
      let j = i + 1;
      while (j < code.length && code[j] !== ch) {
        if (code[j] === "\\" && ch !== "`") j += 1;
        j += 1;
      }
      if (j < code.length) j += 1;
      push(code.slice(i, j), "text-amber-300");
      i = j;
      atCommandStart = false;
      continue;
    }
    if (ch === "$") {
      const match = /^\$(?:\{[^}]*\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@*#?!$-])/.exec(code.slice(i));
      if (match) {
        push(match[0], "text-fuchsia-300");
        i += match[0].length;
        atCommandStart = false;
        continue;
      }
    }
    if (OPERATORS.has(ch)) {
      let j = i + 1;
      if (
        (ch === "&" || ch === "|" || ch === "<" || ch === ">") &&
        code[i + 1] === ch
      ) {
        j += 1;
      }
      push(code.slice(i, j), "text-sky-400");
      i = j;
      atCommandStart = COMMAND_START_CHARS.has(ch);
      continue;
    }
    let j = i;
    while (
      j < code.length &&
      !/[\s;|&()<>"'`$]/.test(code[j])
    ) {
      j += 1;
    }
    if (j === i) {
      push(ch, "text-slate-200");
      i += 1;
      continue;
    }
    const word = code.slice(i, j);
    let cls = "text-slate-200";
    const assignment = /^[A-Za-z_][A-Za-z0-9_]*=/.test(word);
    if (assignment) {
      cls = "text-fuchsia-300";
    } else if (atCommandStart) {
      cls = "font-semibold text-emerald-300";
      atCommandStart = false;
    } else if (
      word.startsWith("--") ||
      (word.startsWith("-") && word.length > 1 && !/^-\d/.test(word))
    ) {
      cls = "text-sky-300";
    } else if (/^-?\d+(\.\d+)?$/.test(word)) {
      cls = "text-orange-300";
    }
    push(word, cls);
    i = j;
  }
  return nodes;
}

/** Build an ANSI transcript block for mirroring executed commands into the main terminal. */
export function formatTerminalTranscript(
  command: string,
  stdout: string,
  stderr: string,
  exitCode = 0,
): string {
  const crlf = (value: string) =>
    value.replace(/\r\n/g, "\n").replace(/\r/g, "").replace(/\n/g, "\r\n");
  let out = `\r\n\x1b[36m$ ${command}\x1b[0m\r\n`;
  if (stdout) {
    out += crlf(stdout);
    if (!stdout.endsWith("\n")) out += "\r\n";
  }
  if (stderr) {
    out += `\x1b[31m${crlf(stderr)}`;
    if (!stderr.endsWith("\n")) out += "\r\n";
    out += "\x1b[0m";
  }
  out += `\x1b[90m[exit ${exitCode}]\x1b[0m\r\n`;
  return out;
}


function highlightConfig(
  code: string,
  language: string,
  push: (text: string, cls: string) => void,
): void {
  const lang = (language || "text").toLowerCase();
  if (lang === "json") {
    let i = 0;
    while (i < code.length) {
      const ch = code[i];
      if (ch === '"') {
        let j = i + 1;
        while (j < code.length && code[j] !== '"') {
          if (code[j] === "\\") j += 1;
          j += 1;
        }
        if (j < code.length) j += 1;
        let k = j;
        while (k < code.length && /\s/.test(code[k])) k += 1;
        const isKey = code[k] === ":";
        push(code.slice(i, j), isKey ? "text-sky-300" : "text-amber-300");
        i = j;
        continue;
      }
      if (/[0-9-]/.test(ch) && (i === 0 || /[\s[,:]/.test(code[i - 1]))) {
        const match = /^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/.exec(code.slice(i));
        if (match) {
          push(match[0], "text-orange-300");
          i += match[0].length;
          continue;
        }
      }
      const word = /^(true|false|null)\b/.exec(code.slice(i));
      if (word) {
        push(word[0], "text-fuchsia-300");
        i += word[0].length;
        continue;
      }
      push(ch, "text-slate-500");
      i += 1;
    }
    return;
  }
  const lines = code.split("\n");
  lines.forEach((line, lineIndex) => {
    if (lineIndex > 0) push("\n", "");
    const trimmed = line.trim();
    if (!trimmed) {
      push(line, "");
      return;
    }
    if (trimmed.startsWith("#") || trimmed.startsWith("!")) {
      push(line, "italic text-slate-500");
      return;
    }
    if (lang === "yaml" || lang === "yml") {
      const match = /^(\s*(?:-\s+)?)([^:#][^:]*?):(.*)$/.exec(line);
      if (match) {
        push(match[1], "text-slate-500");
        push(match[2], "text-sky-300");
        push(":", "text-slate-500");
        const rest = match[3];
        if (rest.trim().startsWith("#")) {
          push(rest, "italic text-slate-500");
        } else {
          push(rest, "text-amber-200");
        }
        return;
      }
    }
    if (lang === "properties" || lang === "ini" || lang === "conf") {
      const match = /^(\s*)([^=:#!][^=:]*?)([=:])(.*)$/.exec(line);
      if (match) {
        push(match[1], "text-slate-500");
        push(match[2], "text-sky-300");
        push(match[3], "text-slate-500");
        push(match[4], "text-amber-200");
        return;
      }
    }
    if (lang === "xml" || lang === "html") {
      const parts = line.split(/(<[^>]+>)/g);
      for (const part of parts) {
        if (part.startsWith("<") && part.endsWith(">")) {
          push(part, "text-sky-300");
        } else {
          push(part, "text-amber-200");
        }
      }
      return;
    }
    push(line, "text-slate-200");
  });
}

export default function CodeBlock({
  code,
  mode = "ansi",
  language = "text",
  wrap = true,
  maxHeightClass = "",
  className = "",
}: {
  code: string;
  mode?: "ansi" | "shell" | "config";
  language?: string;
  wrap?: boolean;
  maxHeightClass?: string;
  className?: string;
}) {
  const content = useMemo(() => {
    if (mode === "shell") return highlightShell(code);
    if (mode === "config") {
      const nodes: React.ReactNode[] = [];
      let key = 0;
      highlightConfig(code, language, (text, cls) => {
        nodes.push(
          cls ? (
            <span key={key++} className={cls}>
              {text}
            </span>
          ) : (
            text
          ),
        );
      });
      return nodes;
    }
    return renderAnsi(code);
  }, [code, mode, language]);
  return (
    <pre
      className={`overflow-auto rounded border border-ink-700 bg-ink-950 p-2.5 font-mono text-[11px] leading-relaxed ${
        wrap ? "whitespace-pre-wrap break-words" : "whitespace-pre"
      } ${maxHeightClass} ${className}`}
    >
      <code>{content}</code>
    </pre>
  );
}

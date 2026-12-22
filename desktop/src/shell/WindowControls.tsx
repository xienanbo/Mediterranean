import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

export function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const sync = () => {
      win
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => {});
    };
    sync();
    win
      .onResized(sync)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const btnCls =
    "flex h-full w-[46px] items-center justify-center text-slate-300 transition-colors";
  return (
    <div className="flex h-full shrink-0 items-stretch">
      <button
        type="button"
        aria-label="最小化"
        title="最小化"
        onClick={() => getCurrentWindow().minimize().catch(() => {})}
        className={`${btnCls} hover:bg-white/10 active:bg-white/5`}
      >
        <span className="caption-icon">&#xE921;</span>
      </button>
      <button
        type="button"
        aria-label={maximized ? "还原" : "最大化"}
        title={maximized ? "还原" : "最大化"}
        onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
        className={`${btnCls} hover:bg-white/10 active:bg-white/5`}
      >
        <span className="caption-icon">{maximized ? "\uE923" : "\uE922"}</span>
      </button>
      <button
        type="button"
        aria-label="关闭"
        title="关闭"
        onClick={() => getCurrentWindow().close().catch(() => {})}
        className={`${btnCls} hover:bg-[#c42b1c] hover:text-white active:bg-[#c42b1c]/80`}
      >
        <span className="caption-icon">&#xE8BB;</span>
      </button>
    </div>
  );
}

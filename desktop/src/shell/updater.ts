/**
 * Startup auto-update (Tauri updater plugin + GitHub Releases latest.json).
 *
 * Every application launch checks the configured release manifest:
 * - no update / check failure (offline, etc.) -> silently skipped
 * - update available -> message-center entry with download progress, then
 *   install and relaunch automatically
 */
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import type { NotifyInput } from "../MessageCenter";

const UPDATE_KEY = "app-update";
const UPDATE_CHECK_TIMEOUT_MS = 15_000;
let running = false;

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 100 || unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export async function checkForAppUpdate(
  notify: (input: NotifyInput) => string | null,
): Promise<void> {
  if (!inTauri() || import.meta.env.DEV || running) return;
  running = true;
  try {
    const update = await check({ timeout: UPDATE_CHECK_TIMEOUT_MS });
    if (!update) return;

    const current = update.currentVersion || __APP_VERSION__;
    const target = update.version;
    const notes = update.body?.trim() || "（无更新说明）";
    const baseContent =
      `当前版本：v${current}\n最新版本：v${target}\n` +
      (update.date ? `发布时间：${update.date}\n` : "") +
      `更新说明：\n${notes}`;

    const reportProgress = (percent: number) => {
      notify({
        key: UPDATE_KEY,
        level: "info",
        title: `发现新版本 v${target}`,
        summary: `正在后台下载更新 ${percent}%`,
        content: `${baseContent}\n\n下载完成后将自动安装并重启应用。`,
        page: "系统更新",
        muteable: false,
        toast: false,
      });
    };

    notify({
      key: UPDATE_KEY,
      level: "info",
      title: `发现新版本 v${target}`,
      summary: `当前 v${current} → v${target}，正在后台下载更新…`,
      content: `${baseContent}\n\n下载完成后将自动安装并重启应用。`,
      page: "系统更新",
      muteable: false,
    });

    let total = 0;
    let downloaded = 0;
    let lastPercent = -1;
    await update.downloadAndInstall(
      (event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          reportProgress(0);
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          const percent =
            total > 0
              ? Math.min(99, Math.round((downloaded / total) * 100))
              : 0;
          if (percent !== lastPercent) {
            lastPercent = percent;
            reportProgress(percent);
          }
        } else if (event.event === "Finished") {
          notify({
            key: UPDATE_KEY,
            level: "info",
            title: `新版本 v${target} 下载完成`,
            summary: "正在安装更新并重启应用…",
            content: `${baseContent}\n\n已下载 ${formatSize(total || downloaded)}，正在安装并重启应用。`,
            page: "系统更新",
            muteable: false,
          });
        }
      },
      { timeout: 10 * 60 * 1000 },
    );

    // On Windows the passive NSIS updater normally restarts the app itself;
    // relaunch covers platforms/modes where it does not.
    try {
      await relaunch();
    } catch {
      /* process may already be restarting */
    }
  } catch (err) {
    console.warn("检查或安装更新失败", err);
  } finally {
    running = false;
  }
}

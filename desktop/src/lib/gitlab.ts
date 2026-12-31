import type { GitLabSyncResult } from "../api/types";

export function gitLabSyncNotification(result: GitLabSyncResult): {
  level: "success" | "warning";
  title: string;
  summary: string;
  content: string;
} {
  const failed = result.failed.length;
  const summary = `「${result.account_name}」共 ${result.total_projects} 个项目：新克隆 ${result.cloned.length}，纳入已有 ${result.adopted.length}${failed > 0 ? `，失败 ${failed}` : ""}`;
  const lines = [summary];
  for (const name of result.cloned) lines.push(`克隆：${name}`);
  for (const name of result.adopted) lines.push(`纳入已有：${name}`);
  for (const failure of result.failed) {
    lines.push(`失败 ${failure.project}：${failure.error}`);
  }
  return {
    level: failed > 0 ? "warning" : "success",
    title: failed > 0 ? "GitLab 项目同步完成（部分失败）" : "GitLab 项目同步完成",
    summary,
    content: lines.join("\n"),
  };
}

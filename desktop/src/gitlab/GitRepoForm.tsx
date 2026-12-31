import { useEffect, useState } from "react";
import { toErrorMessage } from "../api/errors";
import { addGitRepo, updateGitRepo } from "../api/release";
import type { GitRepoInfo } from "../api/types";
import { formInputCls } from "../lib/ui";

export function GitRepoForm({
  mode = "add",
  repo,
  formId,
  onSaved,
  onActionState,
}: {
  mode?: "add" | "edit";
  repo?: GitRepoInfo;
  formId: string;
  onSaved: (repo: GitRepoInfo) => void | Promise<void>;
  onActionState: (state: { busy: boolean; testing: boolean }) => void;
}) {
  const isEdit = mode === "edit";
  const [name, setName] = useState(repo?.name ?? "");
  const [path, setPath] = useState(repo?.path ?? "");
  const [service, setService] = useState(repo?.service ?? "");
  const [remote, setRemote] = useState(repo?.remote ?? "origin");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    onActionState({ busy, testing: false });
  }, [busy, onActionState]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      let saved: GitRepoInfo;
      if (isEdit && repo) {
        saved = await updateGitRepo({
          repoRef: repo.id,
          name: name.trim(),
          path: path.trim(),
          service: service.trim() || null,
          remote: remote.trim() || null,
        });
      } else {
        saved = await addGitRepo({
          name: name.trim(),
          path: path.trim(),
          service: service.trim() || null,
          remote: remote.trim() || null,
        });
      }
      await onSaved(saved);
    } catch (err) {
      setError(toErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form id={formId} onSubmit={submit} className="space-y-2 text-sm">
      <input
        className={formInputCls}
        placeholder="仓库名称（唯一，如 gateway）"
        value={name}
        onChange={(e) => setName(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        placeholder="本机仓库绝对路径（如 D:\\workspace\\gateway）"
        value={path}
        onChange={(e) => setPath(e.target.value)}
        required
      />
      <input
        className={formInputCls}
        placeholder="Jenkins 服务名（可选，默认同仓库名）"
        value={service}
        onChange={(e) => setService(e.target.value)}
      />
      <input
        className={formInputCls}
        placeholder="远端名（默认 origin）"
        value={remote}
        onChange={(e) => setRemote(e.target.value)}
      />
      <div className="text-[10px] text-slate-500">
        仅登记仓库路径；远端凭据由系统 git 管理，程序运行期间会定时 fetch。
      </div>
      {error && <div className="text-xs text-rose-400 break-all">{error}</div>}
    </form>
  );
}

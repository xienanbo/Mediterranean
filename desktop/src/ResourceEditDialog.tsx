import { useEffect, useState } from "react";
import { GitRepoForm } from "./gitlab/GitRepoForm";
import { JenkinsServerForm } from "./jenkins/JenkinsServerForm";
import { CloudAccountForm } from "./cloud/CloudAccountForm";
import { providerLabel } from "./cloud/model";
import { RegistrySourceForm } from "./registry/RegistrySourceForm";
import { GitLabAccountForm } from "./gitlab/GitLabAccountForm";
import { HostForm } from "./workspace/HostForms";
import type { Host } from "./workspace/types";
import { btnCls } from "./lib/ui";
import type { CloudAccount } from "./cloud/model";
import type { RegistrySource } from "./registry/model";
import type {
  GitLabAccountInfo,
  GitLabSyncResult,
  GitRepoInfo,
  JenkinsServerInfo,
  ResourceActionTarget,
} from "./resources";

export type EditResourceTarget = ResourceActionTarget | { kind: "host"; host: Host };

export type EditResourceSaved =
  | { kind: "host"; value: Host }
  | { kind: "cloud"; value: CloudAccount }
  | { kind: "registry"; value: RegistrySource }
  | { kind: "git"; value: GitRepoInfo }
  | {
      kind: "gitlab";
      value: GitLabAccountInfo;
      sync?: GitLabSyncResult;
      syncError?: string;
    }
  | { kind: "jenkins"; value: JenkinsServerInfo };

function dialogTitle(target: EditResourceTarget): string {
  switch (target.kind) {
    case "host":
      return "编辑SSH";
    case "cloud":
      return `编辑${providerLabel(target.account.provider)}`;
    case "registry":
      return "编辑Nacos";
    case "git":
      return "编辑GitLab仓库";
    case "gitlab":
      return "编辑GitLab";
    case "jenkins":
      return "编辑Jenkins";
  }
}

export default function ResourceEditDialog({
  target,
  onClose,
  onSaved,
}: {
  target: EditResourceTarget;
  onClose: () => void;
  onSaved: (result: EditResourceSaved) => void | Promise<void>;
}) {
  const [formState, setFormState] = useState({ busy: false, testing: false });
  const [testNonce, setTestNonce] = useState(0);
  const formId = "edit-resource-form";
  const canTest =
    target.kind === "host" ||
    target.kind === "cloud" ||
    target.kind === "registry" ||
    target.kind === "gitlab";

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function renderForm() {
    switch (target.kind) {
      case "host":
        return (
          <HostForm
            mode="edit"
            host={target.host}
            embedded
            formId={formId}
            testNonce={testNonce}
            onActionState={setFormState}
            onSaved={(host) => onSaved({ kind: "host", value: host })}
            onCancel={onClose}
          />
        );
      case "cloud":
        return (
          <CloudAccountForm
            mode="edit"
            account={target.account}
            embedded
            formId={formId}
            testNonce={testNonce}
            onActionState={setFormState}
            onSaved={(account) => onSaved({ kind: "cloud", value: account })}
            onCancel={onClose}
          />
        );
      case "registry":
        return (
          <RegistrySourceForm
            mode="edit"
            source={target.source}
            embedded
            formId={formId}
            testNonce={testNonce}
            onActionState={setFormState}
            onSaved={(source) => onSaved({ kind: "registry", value: source })}
            onCancel={onClose}
          />
        );
      case "git":
        return (
          <GitRepoForm
            mode="edit"
            repo={target.repo}
            formId={formId}
            onActionState={setFormState}
            onSaved={(repo) => onSaved({ kind: "git", value: repo })}
          />
        );
      case "gitlab":
        return (
          <GitLabAccountForm
            mode="edit"
            account={target.account}
            embedded
            formId={formId}
            testNonce={testNonce}
            onActionState={setFormState}
            onSaved={(account, sync, syncError) =>
              onSaved({ kind: "gitlab", value: account, sync, syncError })
            }
            onCancel={onClose}
          />
        );
      case "jenkins":
        return (
          <JenkinsServerForm
            mode="edit"
            server={target.server}
            formId={formId}
            onActionState={setFormState}
            onSaved={(server) => onSaved({ kind: "jenkins", value: server })}
          />
        );
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div
        role="dialog"
        aria-modal="true"
        className="flex h-[580px] max-h-[90vh] w-[760px] max-w-[94vw] flex-col overflow-hidden rounded-xl border border-ink-600 bg-ink-900 shadow-2xl"
      >
        <div className="flex h-12 shrink-0 items-center justify-between border-b border-ink-700 px-4">
          <div className="text-sm font-medium text-sky-400">
            {dialogTitle(target)}
          </div>
          <button
            type="button"
            onClick={onClose}
            className="text-slate-400 hover:text-slate-200"
            title="关闭（Esc）"
          >
            ✕
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto p-4">
          {renderForm()}
        </div>

        <div className="flex h-12 shrink-0 items-center justify-end gap-2 border-t border-ink-700 px-4 text-xs">
          {canTest && (
            <button
              type="button"
              onClick={() => setTestNonce((value) => value + 1)}
              disabled={formState.testing || formState.busy}
              className="rounded border border-sky-600 px-3 py-1 text-xs text-sky-300 hover:bg-ink-800 disabled:opacity-50"
            >
              {formState.testing ? "测试中…" : "测试连接"}
            </button>
          )}
          <button
            type="submit"
            form={formId}
            disabled={formState.busy || formState.testing}
            className={btnCls}
          >
            {formState.busy ? "保存中…" : "保存"}
          </button>
        </div>
      </div>
    </div>
  );
}

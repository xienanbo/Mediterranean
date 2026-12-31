import { useEffect, useMemo, useState } from "react";
import { useMessageNotifier } from "./MessageCenter";
import { AddItemIcon } from "./AddIcons";
import { btnCls, btnGhostCls, inputCls } from "./lib/ui";
import { providerLabel } from "./cloud/model";
import { CloudAccountForm } from "./cloud/CloudAccountForm";
import { RegistrySourceForm } from "./registry/RegistrySourceForm";
import { GitLabAccountForm } from "./gitlab/GitLabAccountForm";
import { JenkinsServerForm } from "./jenkins/JenkinsServerForm";
import { ChannelForm } from "./alerts/ChannelForm";
import { AlertRuleForm } from "./alerts/AlertRuleForm";
import { HostForm } from "./workspace/HostForms";
import type { CloudAccount } from "./cloud/model";
import type { RegistrySource } from "./registry/model";

export type AddResourceKind = "host" | "cloud" | "registry" | "release" | "alerts";

type ResourceKey =
  | "host"
  | "aliyun"
  | "huawei"
  | "tencent"
  | "nacos"
  | "git"
  | "jenkins"
  | "webhook"
  | "feishu"
  | "alert-rule";

interface AddItem {
  key: ResourceKey;
  label: string;
  category: string;
  kind: AddResourceKind;
}

interface AddCategory {
  key: string;
  label: string;
  items: AddItem[];
}

const ALL_ITEMS: AddItem[] = [
  {
    key: "host",
    label: "SSH",
    category: "主机",
    kind: "host",
  },
  {
    key: "aliyun",
    label: "阿里云",
    category: "云平台",
    kind: "cloud",
  },
  {
    key: "huawei",
    label: "华为云",
    category: "云平台",
    kind: "cloud",
  },
  {
    key: "tencent",
    label: "腾讯云",
    category: "云平台",
    kind: "cloud",
  },
  {
    key: "nacos",
    label: "Nacos",
    category: "注册配置中心",
    kind: "registry",
  },
  {
    key: "git",
    label: "GitLab",
    category: "代码仓库",
    kind: "release",
  },
  {
    key: "jenkins",
    label: "Jenkins",
    category: "代码仓库",
    kind: "release",
  },
  {
    key: "webhook",
    label: "Webhook",
    category: "预警",
    kind: "alerts",
  },
  {
    key: "feishu",
    label: "飞书",
    category: "预警",
    kind: "alerts",
  },
  {
    key: "alert-rule",
    label: "预警规则",
    category: "预警",
    kind: "alerts",
  },
];

const CATEGORIES: AddCategory[] = [
  { key: "all", label: "全部", items: ALL_ITEMS },
  {
    key: "host",
    label: "主机",
    items: ALL_ITEMS.filter((item) => item.category === "主机"),
  },
  {
    key: "cloud",
    label: "云平台",
    items: ALL_ITEMS.filter((item) => item.category === "云平台"),
  },
  {
    key: "registry",
    label: "注册配置中心",
    items: ALL_ITEMS.filter((item) => item.category === "注册配置中心"),
  },
  {
    key: "repo",
    label: "代码仓库",
    items: ALL_ITEMS.filter((item) => item.category === "代码仓库"),
  },
  {
    key: "alerts",
    label: "预警",
    items: ALL_ITEMS.filter((item) => item.category === "预警"),
  },
];

const KIND_PAGE: Record<AddResourceKind, { page: string; pageId: string }> = {
  host: { page: "工作台", pageId: "workspace" },
  cloud: { page: "云平台", pageId: "cloud" },
  registry: { page: "注册配置中心", pageId: "registry" },
  release: { page: "发版与代码", pageId: "release" },
  alerts: { page: "预警", pageId: "alerts" },
};

export default function AddCenterDialog({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: (kind: AddResourceKind) => void | Promise<void>;
}) {
  const notify = useMessageNotifier();
  const [step, setStep] = useState<1 | 2>(1);
  const [categoryKey, setCategoryKey] = useState("all");
  const [selectedKey, setSelectedKey] = useState<ResourceKey | null>(null);
  const [displayMode, setDisplayMode] = useState<"grid" | "list">("grid");
  const [query, setQuery] = useState("");
  const [formState, setFormState] = useState({ busy: false, testing: false });
  const [testNonce, setTestNonce] = useState(0);
  const formId = "add-center-form";

  const category = CATEGORIES.find((item) => item.key === categoryKey) ?? CATEGORIES[0];
  const selected = useMemo(
    () => ALL_ITEMS.find((item) => item.key === selectedKey) ?? null,
    [selectedKey],
  );
  const trimmedQuery = query.trim();
  const searching = trimmedQuery.length > 0;
  const visibleItems = useMemo(() => {
    if (!searching) return category.items;
    const lowered = trimmedQuery.toLowerCase();
    return ALL_ITEMS.filter((item) =>
      `${item.label} ${item.category} ${item.key}`.toLowerCase().includes(lowered),
    );
  }, [searching, trimmedQuery, category]);
  const canTest =
    selected?.key === "host" ||
    selected?.key === "aliyun" ||
    selected?.key === "huawei" ||
    selected?.key === "tencent" ||
    selected?.key === "nacos" ||
    selected?.key === "git";

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  function chooseCategory(key: string) {
    setCategoryKey(key);
    setSelectedKey(null);
    setQuery("");
  }

  function enterDetail(item: AddItem) {
    setSelectedKey(item.key);
    setTestNonce(0);
    setFormState({ busy: false, testing: false });
    setStep(2);
  }

  function next() {
    if (selected) enterDetail(selected);
  }

  function back() {
    setTestNonce(0);
    setFormState({ busy: false, testing: false });
    setStep(1);
  }

  function created(item: AddItem, summary: string) {
    const page =
      item.key === "git"
        ? { page: "GitLab", pageId: "gitlab" }
        : item.key === "jenkins"
          ? { page: "Jenkins", pageId: "jenkins" }
          : KIND_PAGE[item.kind];
    notify({
      level: "success",
      title: "已添加",
      summary,
      page: page.page,
      pageId: page.pageId,
      key: `add-center-${item.key}`,
    });
    void onCreated(item.kind);
    onClose();
  }

  function renderForm(item: AddItem) {
    if (item.key === "host") {
      return (
        <HostForm
          key={item.key}
          mode="add"
          embedded
          formId={formId}
          testNonce={testNonce}
          onActionState={setFormState}
          onSaved={async (host) => {
            notify({
              level: "success",
              title: "已添加主机",
              summary: `「${host.name}」${host.username}@${host.address}:${host.port}`,
              page: "工作台",
              pageId: "workspace",
              key: "add-center-host",
            });
            await onCreated("host");
            onClose();
          }}
          onCancel={back}
        />
      );
    }
    if (item.key === "aliyun" || item.key === "huawei" || item.key === "tencent") {
      return (
        <CloudAccountForm
          key={item.key}
          mode="add"
          initialProvider={item.key as "aliyun" | "huawei" | "tencent"}
          embedded
          formId={formId}
          testNonce={testNonce}
          onActionState={setFormState}
          onSaved={async (account: CloudAccount) => {
            created(item, `「${account.name}」（${providerLabel(account.provider)}）`);
          }}
          onCancel={back}
        />
      );
    }
    if (item.key === "nacos") {
      return (
        <RegistrySourceForm
          key={item.key}
          mode="add"
          embedded
          formId={formId}
          testNonce={testNonce}
          onActionState={setFormState}
          onSaved={async (source: RegistrySource) => {
            created(item, `「${source.name}」（${source.provider}）`);
          }}
          onCancel={back}
        />
      );
    }
    if (item.key === "git") {
      return (
        <GitLabAccountForm
          key={item.key}
          mode="add"
          embedded
          formId={formId}
          testNonce={testNonce}
          onActionState={setFormState}
          onSaved={async (account, sync, syncError) => {
            const page = { page: "GitLab", pageId: "gitlab" };
            if (syncError) {
              notify({
                level: "warning",
                title: "GitLab 已添加，但项目同步失败",
                summary: `「${account.name}」已保存，同步失败：${syncError.slice(0, 80)}`,
                content: `GitLab 账号「${account.name}」已保存，但同步项目失败：\n${syncError}`,
                ...page,
                key: "add-center-git",
              });
              void onCreated(item.kind);
              onClose();
              return;
            }
            if (sync) {
              const failed = sync.failed.length;
              const summary = `「${account.name}」共 ${sync.total_projects} 个项目：新克隆 ${sync.cloned.length}，纳入已有 ${sync.adopted.length}${failed > 0 ? `，失败 ${failed}` : ""}`;
              const lines = [summary];
              for (const name of sync.cloned) lines.push(`克隆：${name}`);
              for (const name of sync.adopted) lines.push(`纳入已有：${name}`);
              for (const failure of sync.failed) {
                lines.push(`失败 ${failure.project}：${failure.error}`);
              }
              notify({
                level: failed > 0 ? "warning" : "success",
                title: failed > 0 ? "GitLab 已添加（部分项目失败）" : "GitLab 已添加",
                summary,
                content: lines.join("\n"),
                ...page,
                key: "add-center-git",
              });
              void onCreated(item.kind);
              onClose();
              return;
            }
            created(item, `「${account.name}」已添加`);
          }}
          onCancel={back}
        />
      );
    }
    if (item.key === "jenkins") {
      return (
        <JenkinsServerForm
          key={item.key}
          formId={formId}
          onActionState={setFormState}
          onSaved={() => {
            created(item, "Jenkins 已添加");
          }}
        />
      );
    }
    if (item.key === "webhook" || item.key === "feishu") {
      return (
        <ChannelForm
          key={item.key}
          initialKind={item.key}
          formId={formId}
          onActionState={setFormState}
          onSaved={() => {
            created(item, item.key === "feishu" ? "飞书机器人渠道已添加" : "Webhook 渠道已添加");
          }}
        />
      );
    }
    if (item.key === "alert-rule") {
      return (
        <AlertRuleForm
          key={item.key}
          formId={formId}
          onActionState={setFormState}
          onSaved={() => {
            created(item, "预警规则已添加");
          }}
        />
      );
    }
    return null;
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
            {step === 1 ? "添加资源" : selected ? `添加${selected.label}` : "添加资源"}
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

        <div className="relative min-h-0 flex-1 overflow-hidden">
          <div
            className={`flex h-full w-[200%] transition-transform duration-300 ease-out ${
              step === 2 ? "-translate-x-1/2" : "translate-x-0"
            }`}
          >
            <div className="flex h-full w-1/2 min-h-0">
              <aside className="w-40 shrink-0 overflow-y-auto border-r border-ink-700 bg-ink-950/40 p-2 text-xs">
                {CATEGORIES.map((item) => (
                  <button
                    key={item.key}
                    type="button"
                    onClick={() => chooseCategory(item.key)}
                    className={`mb-1 flex w-full items-center justify-between rounded px-2 py-1.5 text-left ${
                      category.key === item.key
                        ? "bg-ink-700 text-sky-300"
                        : "text-slate-300 hover:bg-ink-800"
                    }`}
                  >
                    <span>{item.label}</span>
                    <span className="text-[10px] text-slate-500">{item.items.length}</span>
                  </button>
                ))}
              </aside>
              <div className="flex min-h-0 flex-1 flex-col">
                <div className="flex shrink-0 items-center gap-2 border-b border-ink-700 px-3 py-2">
                  <div className="flex shrink-0 overflow-hidden rounded border border-ink-600 text-[11px]">
                    <button
                      type="button"
                      onClick={() => setDisplayMode("grid")}
                      title="块视图"
                      className={`px-2.5 py-1 ${
                        displayMode === "grid"
                          ? "bg-ink-700 text-sky-300"
                          : "text-slate-400 hover:bg-ink-800"
                      }`}
                    >
                      块
                    </button>
                    <button
                      type="button"
                      onClick={() => setDisplayMode("list")}
                      title="列表视图"
                      className={`px-2.5 py-1 ${
                        displayMode === "list"
                          ? "bg-ink-700 text-sky-300"
                          : "text-slate-400 hover:bg-ink-800"
                      }`}
                    >
                      列表
                    </button>
                  </div>
                  <input
                    className={`${inputCls} min-w-0 flex-1`}
                    placeholder="搜索全部资源…"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                </div>
                <div className="min-h-0 flex-1 overflow-y-auto p-3">
                  <div className="mb-2 text-[11px] text-slate-500">
                    {searching
                      ? `搜索“${trimmedQuery}” · 全部分类 · ${visibleItems.length} 项`
                      : `${category.label} · ${visibleItems.length} 项`}
                  </div>
                  {visibleItems.length === 0 ? (
                    <div className="flex h-40 items-center justify-center text-xs text-slate-600">
                      没有匹配的资源
                    </div>
                  ) : displayMode === "grid" ? (
                    <div className="grid grid-cols-4 gap-2">
                      {visibleItems.map((item) => (
                        <button
                          key={item.key}
                          type="button"
                          onClick={() => setSelectedKey(item.key)}
                          onDoubleClick={() => enterDetail(item)}
                          className={`flex h-full min-h-[88px] flex-col items-center justify-center gap-2 rounded-lg border px-2 py-3 text-xs ${
                            selectedKey === item.key
                              ? "border-sky-500 bg-sky-950/40 ring-1 ring-sky-500/40"
                              : "border-ink-700 bg-ink-900 hover:border-ink-600 hover:bg-ink-800/60"
                          }`}
                        >
                          <AddItemIcon itemKey={item.key} size="md" />
                          <span className="text-xs font-medium text-slate-200">
                            {item.label}
                          </span>
                        </button>
                      ))}
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {visibleItems.map((item) => (
                        <button
                          key={item.key}
                          type="button"
                          onClick={() => setSelectedKey(item.key)}
                          onDoubleClick={() => enterDetail(item)}
                          className={`flex w-full items-center gap-3 rounded-lg border px-3 py-2 text-left text-xs ${
                            selectedKey === item.key
                              ? "border-sky-500 bg-sky-950/40 ring-1 ring-sky-500/40"
                              : "border-ink-700 bg-ink-900 hover:border-ink-600 hover:bg-ink-800/60"
                          }`}
                        >
                          <AddItemIcon itemKey={item.key} size="sm" />
                          <span className="text-xs font-medium text-slate-200">
                            {item.label}
                          </span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>

            <div className="flex h-full w-1/2 min-h-0 flex-col">
              <div className="min-h-0 flex-1 overflow-y-auto p-4">
                {step === 2 && selected ? renderForm(selected) : null}
              </div>
            </div>
          </div>
        </div>

        <div className="flex h-12 shrink-0 items-center justify-between border-t border-ink-700 px-4 text-xs">
          {step === 1 ? (
            <>
              <span className="truncate text-slate-500">
                {selected ? `已选择：${selected.label}` : "点击选择或双击直接进入"}
              </span>
              <button
                type="button"
                onClick={next}
                disabled={!selected}
                className={btnCls}
              >
                下一步
              </button>
            </>
          ) : (
            <>
              <button type="button" onClick={back} className={btnGhostCls}>
                ← 上一步
              </button>
              <div className="flex items-center gap-2">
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
            </>
          )}
        </div>
      </div>
    </div>
  );
}

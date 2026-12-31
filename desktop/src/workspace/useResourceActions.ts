import { useCallback } from "react";
import { listCloudAccounts, removeCloudAccount, testCloudAccount } from "../api/cloud";
import { toErrorMessage } from "../api/errors";
import { listRegistrySources, removeRegistrySource, testRegistrySource } from "../api/registry";
import {
  removeGitLabAccount,
  removeGitRepo,
  removeJenkinsServer,
  testGitLabAccount,
  testJenkinsServer,
} from "../api/release";
import type { GitLabSyncResult, JenkinsServer, GitLabAccountInfo } from "../api/types";
import { providerLabel } from "../cloud/model";
import { gitLabSyncNotification } from "../lib/gitlab";
import { notifyResourcesChanged } from "../lib/resourceEvents";
import { triggerTask } from "../lib/scheduler";
import type { NotifyInput } from "../MessageCenter";
import type { EditResourceTarget } from "../ResourceEditDialog";
import type { ResourceAction, ResourceActionTarget, ResourceSelection } from "../resources";
import type { RegistrySource } from "../registry/model";
import type { CloudAccount } from "../cloud/model";
import { useConfirm } from "../ui/ConfirmProvider";

/** Resource sidebar context-menu actions: edit, sync, test, delete. */
export function useResourceActions({
  selection,
  setSelection,
  editTarget,
  setEditTarget,
  notify,
  reportError,
  clearGitLabProgress,
}: {
  selection: ResourceSelection;
  setSelection: (selection: ResourceSelection) => void;
  editTarget: EditResourceTarget | null;
  setEditTarget: (target: EditResourceTarget | null) => void;
  notify: (input: NotifyInput) => string | null;
  reportError: (title: string, err: unknown) => void;
  clearGitLabProgress: () => void;
}) {
  const confirm = useConfirm();

  const testResourceTarget = useCallback(
    async (target: ResourceActionTarget) => {
      try {
        if (target.kind === "cloud") {
          const message = await testCloudAccount(target.account.id);
          notify({
            level: "success",
            title: "云账号连接测试通过",
            summary: `「${target.account.name}」${message}`,
            content: `「${target.account.name}」（${providerLabel(target.account.provider)}）：${message}`,
            page: "云平台",
            pageId: "cloud",
          });
        } else if (target.kind === "registry") {
          const message = await testRegistrySource(target.source.id);
          notify({
            level: "success",
            title: "注册中心连接测试通过",
            summary: `「${target.source.name}」${message}`,
            content: `「${target.source.name}」（${target.source.server_url}）：${message}`,
            page: "注册配置中心",
            pageId: "registry",
          });
        } else if (target.kind === "gitlab") {
          const message = await testGitLabAccount(target.account.id);
          notify({
            level: "success",
            title: "GitLab 连接测试通过",
            summary: `「${target.account.name}」${message}`,
            content: `「${target.account.name}」（${target.account.url}）：${message}`,
            page: "GitLab",
            pageId: "gitlab",
          });
        } else if (target.kind === "jenkins") {
          const info = await testJenkinsServer(target.server.id);
          notify({
            level: "success",
            title: "Jenkins 连接正常",
            summary: `「${target.server.name}」${info}`,
            content: `「${target.server.name}」${info}`,
            page: "Jenkins",
            pageId: "jenkins",
            key: "jenkins-test",
          });
        }
      } catch (err) {
        const text = toErrorMessage(err);
        if (target.kind === "cloud") {
          notify({
            level: "error",
            title: `「${target.account.name}」连接测试失败`,
            summary: text.slice(0, 90),
            content: text,
            page: "云平台",
            pageId: "cloud",
          });
        } else if (target.kind === "registry") {
          notify({
            level: "error",
            title: `「${target.source.name}」连接测试失败`,
            summary: text.slice(0, 90),
            content: text,
            page: "注册配置中心",
            pageId: "registry",
          });
        } else if (target.kind === "gitlab") {
          notify({
            level: "error",
            title: `「${target.account.name}」连接测试失败`,
            summary: text.slice(0, 90),
            content: text,
            page: "GitLab",
            pageId: "gitlab",
          });
        } else if (target.kind === "jenkins") {
          notify({
            level: "error",
            title: `「${target.server.name}」连接测试失败`,
            summary: text.slice(0, 90),
            content: text,
            page: "Jenkins",
            pageId: "jenkins",
            key: "jenkins-test",
          });
        }
      }
    },
    [notify],
  );

  const removeCloud = useCallback(
    async (account: CloudAccount) => {
      if (
        !(await confirm({
          title: "删除云账号",
          message: `确定删除云账号「${account.name}」？其凭据与已同步的实例/资源/费用数据会一并删除。`,
          confirmLabel: "删除",
          danger: true,
        }))
      ) {
        return;
      }
      try {
        await removeCloudAccount(account.id);
        if (editTarget?.kind === "cloud" && editTarget.account.id === account.id) {
          setEditTarget(null);
        }
        if (selection.kind === "cloud" && selection.accountId === account.id) {
          const list = await listCloudAccounts();
          if (list[0]) {
            setSelection({
              kind: "cloud",
              accountId: list[0].id,
              resourceType: null,
              itemKey: null,
            });
          } else {
            setSelection({ kind: "host" });
          }
        }
        notifyResourcesChanged();
        notify({
          level: "success",
          title: "云账号已删除",
          summary: `已移除云账号「${account.name}」及其同步数据`,
          page: "云平台",
          pageId: "cloud",
        });
      } catch (err) {
        reportError("删除云账号失败", err);
      }
    },
    [confirm, editTarget, selection, setEditTarget, setSelection, notify, reportError],
  );

  const removeRegistry = useCallback(
    async (source: RegistrySource) => {
      if (
        !(await confirm({
          title: "删除注册中心",
          message: `确定删除注册中心「${source.name}」？其凭据与已同步的服务实例会一并删除。`,
          confirmLabel: "删除",
          danger: true,
        }))
      ) {
        return;
      }
      try {
        await removeRegistrySource(source.id);
        if (editTarget?.kind === "registry" && editTarget.source.id === source.id) {
          setEditTarget(null);
        }
        if (selection.kind === "registry" && selection.sourceId === source.id) {
          const list = await listRegistrySources();
          if (list[0]) {
            setSelection({
              kind: "registry",
              sourceId: list[0].id,
              page: "services",
            });
          } else {
            setSelection({ kind: "host" });
          }
        }
        notifyResourcesChanged();
        notify({
          level: "success",
          title: "注册中心已删除",
          summary: `已移除「${source.name}」及其同步数据`,
          page: "注册配置中心",
          pageId: "registry",
        });
      } catch (err) {
        reportError("删除注册中心失败", err);
      }
    },
    [confirm, editTarget, selection, setEditTarget, setSelection, notify, reportError],
  );

  const removeGitlab = useCallback(
    async (account: GitLabAccountInfo) => {
      if (
        !(await confirm({
          title: "删除 GitLab 账号",
          message: `确定删除 GitLab 账号「${account.name}」？其凭据与已登记的仓库记录会一并删除（本地文件不会删除）。`,
          confirmLabel: "删除",
          danger: true,
        }))
      ) {
        return;
      }
      try {
        await removeGitLabAccount(account.id);
        if (editTarget?.kind === "gitlab" && editTarget.account.id === account.id) {
          setEditTarget(null);
        }
        if (selection.kind === "gitlab" && selection.repoId) {
          setSelection({ kind: "gitlab", repoId: null });
        }
        notifyResourcesChanged();
        notify({
          level: "success",
          title: "GitLab 账号已删除",
          summary: `已移除 GitLab 账号「${account.name}」`,
          page: "GitLab",
          pageId: "gitlab",
        });
      } catch (err) {
        reportError("删除 GitLab 账号失败", err);
      }
    },
    [confirm, editTarget, selection, setEditTarget, setSelection, notify, reportError],
  );

  const removeJenkins = useCallback(
    async (server: JenkinsServer) => {
      if (
        !(await confirm({
          title: "删除 Jenkins 服务器",
          message: `确定删除 Jenkins 服务器「${server.name}」？其令牌与已同步任务会一并删除。`,
          confirmLabel: "删除",
          danger: true,
        }))
      ) {
        return;
      }
      try {
        await removeJenkinsServer(server.id);
        if (editTarget?.kind === "jenkins" && editTarget.server.id === server.id) {
          setEditTarget(null);
        }
        if (selection.kind === "jenkins") {
          setSelection({ kind: "jenkins", groupKey: null, jobId: null });
        }
        notifyResourcesChanged();
        notify({
          level: "success",
          title: "Jenkins 服务器已删除",
          summary: `已移除 Jenkins 服务器「${server.name}」及其同步任务`,
          page: "Jenkins",
          pageId: "jenkins",
        });
      } catch (err) {
        reportError("删除 Jenkins 服务器失败", err);
      }
    },
    [confirm, editTarget, selection, setEditTarget, setSelection, notify, reportError],
  );

  const removeResourceTarget = useCallback(
    async (target: ResourceActionTarget) => {
      if (target.kind === "cloud") {
        await removeCloud(target.account);
      } else if (target.kind === "registry") {
        await removeRegistry(target.source);
      } else if (target.kind === "git") {
        const { repo } = target;
        if (
          !(await confirm({
            title: "删除仓库",
            message: `确定删除仓库「${repo.name}」？仅移除登记信息，不会删除本地仓库文件。`,
            confirmLabel: "删除",
            danger: true,
          }))
        ) {
          return;
        }
        try {
          await removeGitRepo(repo.name);
          if (editTarget?.kind === "git" && editTarget.repo.id === repo.id) {
            setEditTarget(null);
          }
          if (selection.kind === "gitlab" && selection.repoId === repo.id) {
            setSelection({ kind: "gitlab", repoId: null });
          }
          notifyResourcesChanged();
          notify({
            level: "success",
            title: "仓库已删除",
            summary: `已移除仓库「${repo.name}」`,
            page: "GitLab",
            pageId: "gitlab",
          });
        } catch (err) {
          reportError("删除仓库失败", err);
        }
      } else if (target.kind === "gitlab") {
        await removeGitlab(target.account);
      } else if (target.kind === "jenkins") {
        await removeJenkins(target.server);
      }
    },
    [
      removeCloud,
      removeRegistry,
      removeGitlab,
      removeJenkins,
      confirm,
      editTarget,
      selection,
      setEditTarget,
      setSelection,
      notify,
      reportError,
    ],
  );

  const handleResourceAction = useCallback(
    async (action: ResourceAction, target: ResourceActionTarget) => {
      if (action === "edit") {
        setEditTarget(target);
        return;
      }
      if (action === "sync") {
        if (target.kind === "gitlab") {
          try {
            const outcome = await triggerTask<{
              results: GitLabSyncResult[];
              errors: string[];
            }>("gitlab.sync", { accountId: target.account.id });
            const result = outcome.results?.[0];
            if (result) {
              notifyResourcesChanged();
              notify({
                ...gitLabSyncNotification(result),
                page: "GitLab",
                pageId: "gitlab",
                key: `gitlab-sync-${target.account.id}`,
              });
            }
            if (outcome.errors && outcome.errors.length > 0) {
              const text = outcome.errors.join("\n");
              notify({
                level: "error",
                title: "同步 GitLab 项目部分失败",
                summary: text.slice(0, 90),
                content: text,
                page: "GitLab",
                pageId: "gitlab",
                key: `gitlab-sync-error-${target.account.id}`,
              });
            }
          } catch (err) {
            clearGitLabProgress();
            const text = toErrorMessage(err);
            notify({
              level: "error",
              title: "同步 GitLab 项目失败",
              summary: text.slice(0, 90),
              content: text,
              page: "GitLab",
              pageId: "gitlab",
            });
          }
        }
        return;
      }
      if (action === "test") {
        await testResourceTarget(target);
        return;
      }
      await removeResourceTarget(target);
    },
    [setEditTarget, notify, clearGitLabProgress, testResourceTarget, removeResourceTarget],
  );

  return { handleResourceAction, testResourceTarget, removeResourceTarget };
}

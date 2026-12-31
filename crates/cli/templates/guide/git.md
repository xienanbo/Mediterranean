# Git（本地代码仓库）

管理本机已存在的 git 仓库（不负责克隆）：查看状态/提交、定时 fetch、切换到某个提交或某环境最后一次成功发布的 commit。使用系统 `git`（复用本机 SSH key / credential helper / LFS），所有调用禁止交互式提示（`GIT_TERMINAL_PROMPT=0`）。

## 命令
- `mediterranean git repo add --name <name> --path <绝对路径> [--service <jenkins 服务名>] [--remote origin]`
  - `--service` 默认等于 `--name`，用于匹配 Jenkins 任务 `<service>-<env>`。
- `mediterranean git repo list` / `git repo remove <name>`（仅注销登记，不删除文件）
- `mediterranean git status [--repo <name>]`：实时分支、HEAD、最近提交主题、是否有已跟踪修改（`dirty`）、未跟踪文件（`untracked`）、变更列表。
- `mediterranean git fetch [--repo <name>]`：只执行 `git fetch --prune <remote>`，不移动 HEAD；桌面程序运行期间每 5 分钟自动对本地分支做安全快进（仅在当前分支干净且有 upstream 时 `merge --ff-only`，detached HEAD 或脏工作区只 fetch）。
- `mediterranean git log --repo <name> [--limit 10]`
- `mediterranean git switch --repo <name> (--rev <sha|ref> | --env <env>) [--discard] [--approval <id>] [--wait-approval <秒>] [--dry-run]`
  - 解析出完整 commit SHA 后执行 `git checkout --detach <sha>`（detached HEAD）。
  - `--env`：通过 Jenkins `<service>-<env>` 的最近成功构建解析 commit。
  - 工作区有已跟踪未提交修改时默认拒绝；只有显式 `--discard` 才会 `reset --hard HEAD` 丢弃（未跟踪文件保留）。
  - `--dry-run`：只解析并返回目标 commit，不切换、不触发审批。

## 风险与人工审批
- `git switch` 属于高风险操作，必须经过人工确认：非交互调用（AI/脚本）会得到退出码 3 `confirmation_required` 和 `error.details.approval_id`。
- `--discard` 触发独立规则 `confirm-git-discard`；普通切换触发 `confirm-git-switch`。审批与解析后的 `git switch --repo <name> --rev <完整SHA>[ --discard]` 文本、仓库名、规则 ID 严格绑定且一次性有效（30 分钟）。
- 批准方式：用户在桌面端确认（CLI 会尝试唤起桌面端审批弹窗），或交互终端 `mediterranean approval approve <approval_id>`；之后用**同一条命令**加 `--approval <approval_id>` 重试。加 `--wait-approval <秒>` 可同步等待，批准后自动完成切换并返回结果。`--env` 的审批绑定的是解析时的 SHA，上游发布变化后需重新获取审批。
- 规则来自操作策略（`mediterranean policy list` 的 `operation_rules`，与主机命令规则分开但共用 deny/require_confirm 模型）。

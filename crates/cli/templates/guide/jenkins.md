# Jenkins（发版与构建）

只读查看 Jenkins 任务与最近构建，并解析某个环境最后一次成功发布对应的 git commit。只读操作不需要审批，也不需要 AI 携带任何令牌（令牌保存在本地加密库）。

## 命令
- `mediterranean --json jenkins server add --url https://jenkins.example.com --username <user> --token-stdin [--name default] [--insecure]`
  - 默认名称 `default`；API Token 走 stdin（`--token` 仅兼容，不推荐）；`--insecure` 关闭 TLS 证书校验（自签证书时用）。
- `mediterranean --json jenkins server list` / `jenkins server test [name]` / `jenkins server remove <name>`
- `mediterranean --json jenkins sync [--server <name>]`
  - 拉取任务列表及每个任务的上次构建/上次成功/上次失败摘要，缓存到本地 SQLite（不拉取全部历史）。
- `mediterranean --json jenkins jobs [--env <dev|test|prod|hw-prod|...>] [--service <gateway|...>] [--search <text>]`
  - 任务名约定 `<service>-<env>`（如 `gateway-dev`、`gateway-hw-prod`），同步时自动解析 `service` 与 `environment`；没有已知环境后缀时 `environment` 为空。
- `mediterranean --json jenkins builds <job> [--limit 10]`
  - 实时查询 Jenkins 最近构建（上限 50）：编号、结果、时间、耗时、参数、分支、触发人、提交记录、`commit_sha`。
- `mediterranean --json jenkins last-success --job <job>`
- `mediterranean --json jenkins last-success --service <service> --env <env>`
  - 返回最近一次成功构建及其 git commit SHA（优先构建执行记录中的 revision，其次提交参数/changeSet）。
  - 若构建记录里没有 git 提交信息，会明确报错而不是猜测。

## 与本地代码切换联动
`mediterranean --json git switch --repo <repo> --env <env>` 会用该仓库的 `service`（默认等于仓库名）查找 `<service>-<env>` 任务，取最近成功构建的 commit SHA 并切换到该提交。

## 典型流程
1. `jenkins sync` → `jenkins jobs --env prod` 看各服务最近发布。
2. `jenkins builds gateway-dev --limit 5` 看具体构建详情。
3. 需要回溯代码：`git switch --repo gateway --env dev`（高风险，见 guide git 的审批流程）。

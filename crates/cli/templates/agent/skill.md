# Mediterranean 运维工作台

通过本机 CLI `mediterranean` 操作已经在 Mediterranean 中配置好的资源：SSH 主机、内置巡检模块、云账号、Nacos 注册配置中心、告警。凭据由 Mediterranean 自己管理和使用，**你不需要也不应该向 CLI 传递任何密钥**。

## 每次先取实时信息（不要凭记忆）
- `mediterranean --json context`：当前主机列表、资源数量、待审批请求、版本与数据目录。
- `mediterranean manifest`：完整命令自描述（参数、风险、示例、敏感参数）。
- `mediterranean guide`：主题指南列表；`mediterranean guide <topic>` 获取详细说明（overview / exec / hosts / modules / cloud / registry / alerts / approvals / agent / jenkins / git）。
- `mediterranean --json agent check`：检查本技能/规则是否与当前 CLI 版本匹配；若返回 `stale: true`，把其中的 `command` 交给用户并请求重跑。

## 常用流程
1. 看有什么主机：`mediterranean --json host list` 或 `mediterranean --json context`。
2. 读命令 / 排障：`mediterranean --json exec --host <host> --cmd '<command>'`。
   - 默认单条命令超时 120 秒（`--timeout <秒>`，0 为不限制）；`--json` 输出超过 256 KiB（`--max-output-bytes`，0 为不限制）会截断并标记 `stdout_truncated` / `stderr_truncated`。
   - 不确定风险时先预演：`mediterranean --json exec --host <host> --cmd '<command>' --dry-run`，或 `mediterranean --json policy check --cmd '<command>' --host <host>`。
3. 结构化只读信息优先用内置模块（输出为 JSON，不依赖临时拼命令）：
   `mediterranean --json module run <name> --host <host> --params '<json>'`，模块与参数见 `mediterranean --json module list`。
4. 高风险确认：命令返回退出码 3（`confirmation_required`）时，把 `error.details`（主机、命令、规则、`approval_id`）原样交给用户；用户在桌面端或交互终端批准后，用**同一条命令**加 `--approval <approval_id>` 重试。

## 结果约定
- 所有调用加 `--json`，只读标准输出中的 JSON 信封：`ok` / `data` / `error`（`code`、`message`、`hint`、`retryable`、`details`）/ `meta`。
- 退出码：`0` 成功，`1` 错误，`2` 参数无效，`3` 需要或拒绝确认 / 审批无效，`4` 策略拒绝。
- 失败时先读 `error.hint`；不要猜参数，随时用 `mediterranean manifest` 或 `mediterranean guide <topic>` 核对。

## 安全规则
必须遵守始终加载的 Mediterranean 安全规则：禁止绕过策略门、禁止改写命令规避拒绝、禁止在命令行参数里传递密码或密钥、遇到未知主机指纹交给用户确认。

（本技能由 `mediterranean agent setup` 生成，技能文档版本 {{DOC_VERSION}}，对应 CLI v{{CLI_VERSION}}。）

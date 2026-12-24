# Mediterranean 概览（overview）

Mediterranean 是本机运维工作台：桌面端（Tauri）与 CLI（`mediterranean`）共用同一个数据目录、SQLite 数据库、加密凭据库和策略文件。

## 如何发现能力
- `mediterranean manifest`：由 CLI 命令树直接生成的 JSON 自描述（命令、参数、风险、示例、敏感参数、退出码、输出信封）。
- `mediterranean guide`：主题列表；`mediterranean guide <topic>` 查看详细说明。
- `mediterranean --json context`：当前状态（主机、资源数量、待审批、版本、数据目录）。

## 输出约定
- 加 `--json` 时，标准输出是 JSON 信封：
  `{ "ok": bool, "data": any, "error": null | { "code", "message", "hint", "retryable", "details" }, "meta": { "version", "elapsed_ms", "timestamp" } }`
- 退出码：`0` 成功；`1` 运行错误（未找到、SSH、主机密钥、存储、超时等）；`2` 参数无效；`3` 需要或拒绝人工确认 / 审批无效；`4` 策略拒绝。
- 失败时优先阅读 `error.hint`；`confirmation_required` 的 `error.details` 包含主机、命令、规则与 `approval_id`。

## 安全模型
- 所有远程命令执行（`exec` 与 `module run` 内部命令）都经过策略门：`deny` 直接拒绝，`require_confirm` 需要人工确认。
- 交互终端里会直接提示确认；非交互调用（AI/脚本）会得到 `approval_id`，必须由人在桌面端或交互终端批准（见 `guide approvals`）。
- 主机密钥（known_hosts）首次连接必须由人确认；不一致永远拒绝。
- 凭据（SSH 密码/私钥口令、云账号密钥、注册中心密码、告警签名密钥）加密保存在 vault，CLI 调用时不需要传任何密钥。

## 规则文件
- 内置规则固定启用；自定义规则在数据目录的 `policy.toml`（结构见文件内注释）。
- `mediterranean --json policy list` 查看当前全部规则；`mediterranean --json policy check --cmd '<命令>' --host <主机>` 预检。

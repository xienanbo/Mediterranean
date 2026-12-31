# Mediterranean 概览（overview）

Mediterranean 是本机运维工作台：桌面端（Tauri）与 CLI（`mediterranean`）共用同一个数据目录、SQLite 数据库、加密凭据库和策略文件。

## 如何发现能力
- `mediterranean manifest`：由 CLI 命令树直接生成的 JSON 自描述（命令、参数、风险、示例、敏感参数、退出码）。
- `mediterranean guide`：主题列表；`mediterranean guide <topic>` 查看详细说明。
- `mediterranean hosts`：已配置主机名，每行一个。
- `mediterranean context`：当前状态摘要（主机、资源数量、待审批、版本、数据目录，纯文本）。

## 输出约定
- 全部命令只输出纯文本/原生内容（不再支持 JSON 输入输出）：`exec` 的 stdout/stderr 原样透传，退出码等于远程命令退出码（连接类本地错误 255；审批 3；策略拒绝 4；参数错误 2）。
- 其他命令的退出码：`0` 成功；`1` 运行错误（未找到、SSH、主机密钥、存储、超时等）；`2` 参数无效；`3` 需要或拒绝人工确认 / 审批无效；`4` 策略拒绝。
- 失败时阅读 stderr；审批请求会给出主机、命令与 `approval_id`。
- `mediterranean manifest` 是唯一输出 JSON 的自描述命令（非 ECS 执行交互）。

## 安全模型
- 所有远程命令执行（`exec`）都经过策略门：`deny` 直接拒绝，`require_confirm` 需要人工确认；只读命令替换（如 `$(pgrep java)`）会在递归评估子命令安全后放行，含风险子命令或出现在命令名位置时仍需确认。
- 交互终端里会直接提示确认；非交互调用（AI/脚本）会得到 `approval_id`（或加 `--wait-approval <秒>` 同步等待桌面端确认后自动执行），必须由人在桌面端或交互终端批准（见 `guide approvals`）。
- 主机密钥（known_hosts）首次连接必须由人确认；不一致永远拒绝。
- 凭据（SSH 密码/私钥口令、云账号密钥、注册中心密码、告警签名密钥）加密保存在 vault，CLI 调用时不需要传任何密钥。

## 规则文件
- 内置规则固定启用；自定义规则在数据目录的 `policy.toml`（结构见文件内注释）。
- `mediterranean policy list` 查看当前全部规则；`mediterranean policy check --cmd '<命令>' --host <主机>` 预检（纯文本输出）。

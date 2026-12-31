# Mediterranean

本机 CLI `mediterranean` 把已配置 SSH 主机当 Linux 机器操作：`exec` 输出远程 stdout/stderr，退出码等于远程退出码。凭据由 Mediterranean 管理，**不需要也不应该向 CLI 传递任何密钥**。

## 执行与审批
- 单机：`mediterranean exec <主机> '<linux 命令>'`；批量目标可用逗号、通配符（如 `xchao-prod-*`）或 `all`，按 `==> 主机 <==` 分块输出。平时直接用已知主机名，主机不存在/连接失败再运行 `mediterranean hosts`。
- 命令耗时较长时按需调大 `--timeout <秒>`（默认 120，0 不限）。
- 退出码 3 = 需要人工审批，同步/异步由你决定：
  - 同步：加 `--wait-approval <秒>`（如 120~300，工具超时设得比它更长）；桌面端批准后自动执行并在本次调用返回结果，拒绝或超时仍返回退出码 3。
  - 异步：不加该参数，立即返回 `approval_id`；请用户到桌面端确认，确认后用**同一条命令**加 `--approval <id>` 重试。
  - 审批请求会自动唤起桌面端弹窗；不要改写命令或绕过审批。
- 退出码 4：策略拒绝，把规则和原因告诉用户，禁止改写/拆分/换写法绕过。
- 退出码 255 或含 host key：连接或主机密钥问题；请用户在桌面端测试连接或交互终端 `mediterranean host test <主机>`，不要改 known_hosts。
- 不确定风险可加 `--dry-run` 预演；管道可能掩盖失败时加 `--pipefail`（远端需 bash）。
- 命令不存在时重开终端或调用 `%LOCALAPPDATA%\Mediterranean\bin\mediterranean.exe`；参数见 `mediterranean manifest` / `guide <topic>`。

（本技能由 `mediterranean agent setup` 生成，版本 {{DOC_VERSION}}，CLI v{{CLI_VERSION}}。）

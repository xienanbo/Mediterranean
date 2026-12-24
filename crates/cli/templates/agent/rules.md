## Mediterranean CLI 安全规则（自动生成，请勿手改；由 `mediterranean agent setup` 维护）

1. 调用 Mediterranean CLI 时始终加 `--json`；解析标准输出中的 JSON 信封（`ok` / `data` / `error`），按退出码处理：0 成功、1 错误、2 参数无效、3 需要/拒绝确认或审批无效、4 策略拒绝。
2. 返回 `confirmation_required`（退出码 3）时立即停止：把 `error.details`（主机、命令、规则、`approval_id`）原样告诉用户，等待用户在桌面端或交互终端批准；批准后用**同一条命令**加 `--approval <approval_id>` 重试。禁止伪造确认、自行切换伪终端或绕开审批。
3. 返回 `policy_denied`（退出码 4）时如实报告被拒绝的规则与原因；禁止改写命令、拆分命令或换写法绕过策略。
4. 已配置好的主机、云账号、注册表和凭据由 Mediterranean 直接使用，调用 CLI 不需要也不应携带任何密钥。不要尝试读取或回显 vault 密钥；需要新增凭据时请用户在桌面端填写，或使用 `--password-stdin` / `--secret-access-key-stdin` 等标准输入方式，禁止把密码或密钥写进命令行参数。
5. 遇到 `host_key_error`（退出码 1）不要自行修改 `known_hosts`；请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <host>` 确认指纹后再重试。
6. 当前状态以 `mediterranean --json context` 为准，命令参数以 `mediterranean manifest` 和 `mediterranean guide <topic>` 为准，不要凭记忆假设主机、版本或策略。
7. 会话开始或发现命令不存在、参数与文档不符时，运行 `mediterranean --json agent check`；若 `stale` 为 true，把其中的 `command` 告诉用户并请求重跑。

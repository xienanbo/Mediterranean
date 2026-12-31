## Mediterranean CLI 规则（自动生成，请勿手改；由 `mediterranean agent setup` 维护）

1. 像操作 Linux 一样直接执行：`mediterranean exec <主机> '<linux 命令>'`。stdout/stderr 原样透传，退出码等于远程命令退出码（连接类本地错误为 255）。
2. 批量目标支持逗号分隔主机名、通配符（如 `xchao-prod-*`）或 `all`；输出按主机以 `==> 主机 <==` 分块（stderr 为 `==> 主机 (stderr) <==`）。
3. 无需每次先查主机列表；只有主机不存在/连接失败时才运行 `mediterranean hosts`（每行一个主机名）核对。
4. 管道可能掩盖失败时加 `--pipefail`（远端需 bash）；退出码 3 = 需要人工审批：可加 `--wait-approval <秒>` 同步等待桌面端确认（批准后自动执行并返回结果，工具超时应设得大于等待秒数），或不加则立即返回 `approval_id`、把主机/命令/approval_id 告诉用户，待用户在桌面端批准后用同一条命令加 `--approval <approval_id>` 重试；禁止伪造确认、自行切换伪终端或绕开审批。退出码 4 = 策略拒绝：如实报告规则与原因，禁止改写命令、拆分命令或换写法绕过。
5. 已配置的主机、云账号、注册表和凭据由 Mediterranean 直接使用，调用 CLI 不需要也不应携带任何密钥；不要读取或回显 vault 密钥，新增凭据请用户在桌面端填写或使用 `--password-stdin` 等标准输入方式，禁止把密码/密钥写进命令行参数。
6. 主机密钥错误（host_key_error / 退出码 255）不要自行修改 known_hosts；请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <主机>` 确认指纹后再重试。
7. 命令不存在时先重开终端，或使用 `%LOCALAPPDATA%\Mediterranean\bin\mediterranean.exe`；不要凭记忆猜参数，可用 `mediterranean manifest` / `mediterranean guide <topic>` 核对。

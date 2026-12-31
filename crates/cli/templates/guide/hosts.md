# 主机与凭据（hosts）

## 命令
- `mediterranean hosts`：每行输出一个已配置主机名（最简列表，供 AI/脚本核对）。
- `host list`：列出主机（含 ID、名称、地址、端口、用户名、标签、是否云同步托管）。
- `host add --name <唯一名> --address <IP/域名> --port 22 --username <用户> [--password-stdin | --password <明文>] [--identity-file <路径> [--passphrase-stdin]] [--tags a,b]`
- `host edit <主机名或ID> [--name ...] [--address ...] [--port ...] [--username ...] [--password-stdin | --password ...] [--identity-file ...] [--passphrase-stdin] [--tags a,b]`
- `host test [<主机名或ID>] [--address ... --port ... --username ... --password-stdin | --identity-file ...]`：测试连接。带 `--address` 时测试未保存参数（`saved: false`），不修改主机记录。
- `host remove <主机名或ID>`：移除主机（云同步托管的主机不可删除）。
- `host import [--file <path>]`：从 `~/.ssh/config` 导入主机。

## exec 目标写法
- 单台：`mediterranean exec <主机名或ID> '<命令>'`
- 批量：逗号列表 `a,b`、通配符 `prod-*`（匹配主机名）或 `all`。

## 凭据输入（重要）
- **已配置好的主机**：直接按名称/ID 使用，不需要向 CLI 传任何密钥。
- **新增或修改密码/口令**：优先让用户在桌面端填写，或通过标准输入：
  `printf '%s' "$PASS" | mediterranean host add ... --password-stdin`
  `--password` / `--passphrase` 仅保留兼容，会把明文暴露在进程列表和 shell 历史里，不建议使用。
- 凭据加密写入数据目录下的 `vault.bin`；`vault get` 会输出明文（高风险），AI 不应调用。

## 主机密钥（known_hosts）
- 首次连接未知主机指纹时必须由人确认：桌面端弹窗，或交互终端运行 `mediterranean host test <host>` 输入 `y`。
- 非交互调用遇到未知指纹会返回 `host_key_error`，不会信任，也不会修改记录。
- 指纹不一致永远拒绝并返回错误，不会覆盖已记录指纹。
- `known-hosts list` 查看已信任指纹；`known-hosts remove <host> [--port 22]` 忘记指纹。

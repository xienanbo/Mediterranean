# 远程命令执行（exec）

```
mediterranean --json exec --host <名字或ID> --cmd '<shell 命令>' [选项]
```

## 选项
- `--dry-run`：只评估策略并返回决策，不连接主机、不执行。
- `--approval <id>`：携带人工已批准的审批 ID 重试同一条命令（见下）。
- `--timeout <秒>`：单条远程命令超时，默认 `120`；`0` 表示不限制。超时返回 `timeout` 错误（退出码 1）。
- `--max-output-bytes <字节>`：`--json` 模式下对 stdout/stderr 分别截断的上限，默认 `262144`（256 KiB）；`0` 表示不限制。截断时返回 `stdout_truncated` / `stderr_truncated` 为 `true`，并附带 `stdout_total_bytes` / `stderr_total_bytes`。

## 输出（data）
```json
{
  "host": "web-1",
  "stdout": "...",
  "stdout_truncated": false,
  "stdout_total_bytes": 12,
  "stderr": "",
  "stderr_truncated": false,
  "stderr_total_bytes": 0,
  "exit_code": 0
}
```
注意：`mediterranean` 自身退出码表示调用是否成功（远程命令退出码非 0 时 `--json` 仍返回退出码 0，远程退出码在 `data.exit_code`；非 `--json` 时打印 `[remote exit code: N]`）。

## 策略与确认
1. 先 `resolve_host`（按主机 ID 或名称），再按 `policy` 规则评估命令（包括引号/变量/包装器/shell 嵌套等多种视图，不只看原始字符串）。
2. `deny` → 退出码 4，`error.code = policy_denied`，并写入审计记录与告警。
3. `require_confirm`：
   - 在交互终端（stdin 是 TTY）→ 直接询问 `[y/N]`。
   - 非交互（AI/CI）且未带 `--approval` → 创建一条 5 分钟有效的待审批请求，返回退出码 3、`error.code = confirmation_required`、`error.details = { host, command, rule_id, reason, approval_id }`。
   - 带上人工批准后的 `--approval <id>` 重试同一条命令 → 校验 kind=exec、目标主机名、命令原文、规则 ID 完全一致且未过期未使用后放行；不匹配或过期返回退出码 3、`error.code = approval_invalid`。
4. 未知主机指纹 → 退出码 1、`error.code = host_key_error`；需要用户交互确认（`host test` 或桌面端），不要自行修改 known_hosts。

## 示例
```bash
mediterranean --json exec --host web-1 --cmd 'systemctl status nginx'
mediterranean --json exec --host web-1 --cmd 'uptime' --dry-run
mediterranean --json exec --host web-1 --cmd 'rm -f /tmp/a.log'
# → 退出码 3，记下 error.details.approval_id；请用户在桌面端确认
#   或交互终端执行: mediterranean approval approve <approval_id>
mediterranean --json exec --host web-1 --cmd 'rm -f /tmp/a.log' --approval <approval_id>
```

只读巡检优先使用内置模块（`guide modules`），输出结构化 JSON，避免拼接 shell 命令。

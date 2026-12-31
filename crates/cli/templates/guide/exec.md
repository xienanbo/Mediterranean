# 远程命令执行（exec）

默认行为等同 ssh：输入原生 Linux 命令，stdout/stderr 原样透传，退出码等于远程命令退出码。

```
mediterranean exec <TARGET> '<linux 命令>' [选项]
mediterranean exec <TARGET> '<linux 命令>' --approval <id>
```

`TARGET` 可以是单台主机的名称/ID，也可以是批量目标：

- 逗号分隔：`xchao-prod-01,xchao-prod-02`
- 通配符（匹配主机名）：`xchao-prod-*`
- 全部主机：`all`

旧的 `--host <host> --cmd '<command>'` 写法继续兼容。

## 选项
- `--dry-run`：只评估策略并输出决策，不连接主机、不执行。
- `--approval <id>`：携带人工已批准的审批 ID 重试同一条命令（见下）。
- `--wait-approval <秒>`：命中 `require_confirm` 时同步等待人工在桌面端确认（最长 N 秒），批准后自动继续执行并返回远程结果；省略或 `0` 为异步（立即退出码 3 返回 `approval_id`）。与 `--approval <id>` 连用时也会等待尚未决定的审批。
- `--timeout <秒>`：单条远程命令超时，默认 `120`；`0` 表示不限制。
- `--pipefail`：策略仍按原始命令评估，远端改用 `bash --noprofile --norc -o pipefail -c '<命令>'` 执行，使管道中任一命令失败都影响退出码（远端需安装 bash）。

## 原生输出与退出码
- 单台主机：stdout 原样写到标准输出，stderr 原样写到标准错误，不追加任何提示行。
  - 远程命令退出码非 0 时，`mediterranean` 进程退出码就是远程退出码（如 `ls /nope` 退出 2）。
  - 连接失败、主机不存在、主机密钥错误、超时 → 退出码 `255`（ssh 惯例），stderr 给出简洁错误。
  - 需要审批 → 退出码 `3`；策略拒绝 → 退出码 `4`；参数错误 → 退出码 `2`。
- 批量：逐台执行，按目标顺序输出；每台主机一个块，块首行为 `==> 主机 <==`，stderr 非空时输出 `==> 主机 (stderr) <==` 块，块内保持原生输出。批量命令在执行前先对全部主机做策略预检，避免半执行；全部成功退出 0，有主机返回非 0 则退出对应的非 0 码，连接类错误退出 255。

## 策略与确认
1. 按名称解析主机，再按 `policy` 规则评估命令（包括引号/变量/包装器/shell 嵌套等多种视图）。
2. `deny` → 退出码 4，并写入审计记录与告警。
3. `require_confirm`：
   - 交互终端（stdin 是 TTY）→ 询问 `[y/N]`；批量时一次提示覆盖整批主机。
   - 非交互（AI/CI）且未带 `--approval` → 创建一条 30 分钟有效的待审批请求并尝试唤起桌面端审批弹窗；默认立即退出码 3，stderr 给出 `host`（或 `hosts`）、`command`、`approval_id`。审批绑定当次精确解析出的主机集合 + 命令原文 + 规则集合。
   - 若带 `--wait-approval <秒>` → CLI 等待桌面端人工决定：批准后自动消费审批并执行（同一次调用返回远程输出/退出码）；拒绝或超时退出码 3。
   - 带上人工批准后的 `--approval <id>` 重试同一条命令 → 校验后放行；不匹配、过期或已使用返回退出码 3。
4. 未知主机指纹 → 退出码 255；需要用户在桌面端或交互终端确认（`host test`），不要自行修改 known_hosts。

## 示例
```bash
mediterranean exec xchao-test-1 'top -bn1 | head -n 5'
mediterranean exec xchao-test-1 'free -m'
mediterranean exec 'xchao-prod-*' 'df -h /'
mediterranean exec xchao-test-1 'uptime' --dry-run
mediterranean exec xchao-test-1 'missingcmd | head -n 5' --pipefail
mediterranean exec xchao-test-1 'systemctl restart nginx'
# → 退出码 3，stderr 记下 approval_id；桌面端会弹出审批窗口
# 同步等待人工确认（批准后自动执行并返回结果）：
mediterranean exec xchao-test-1 'systemctl restart nginx' --wait-approval 180
mediterranean exec xchao-test-1 'systemctl restart nginx' --approval <approval_id>
# 长耗时命令可放宽命令执行超时：
mediterranean exec xchao-test-1 'tar -czf /tmp/logs.tar.gz /var/log' --wait-approval 300 --timeout 0
```

输出只有原生文本，不再支持 JSON 输出。

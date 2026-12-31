# CLI 原生模式与批量执行测试报告

- 日期：2026-12-28
- 测试对象：本次改动后的 `target/debug/mediterranean.exe`（版本号暂未提升，仍为 1.3.0；技能/规则文档版本已升到 3）
- 真实主机测试：只执行只读命令（`top`、`free`、`uptime`、`hostname`、`ls` 不存在路径）以及 `--dry-run` 策略预演，**没有在真实主机执行任何风险命令**。
- 审批/批量写操作测试：在 `test/smoke_cli.py` 启动的本地 mock SSH 服务上执行（命令只被 mock 回显，不触达真实主机）。
- 说明：本机 PATH 上已安装的 `mediterranean.exe` 和桌面端仍是旧 1.3.0 构建；下面的新行为来自本次构建的 `target/debug/mediterranean.exe`，发布/重新安装后才会替换本机旧 CLI 与注入文档。

## 1. 最简主机列表 `hosts`

输入：

```bash
mediterranean hosts
```

输出（前 5 行，共 27 台）：

```text
wsl-ubuntu
xchao-ch-01
xchao-ch-02
xchao-ch-03
xchao-ch-04
```

`--json hosts` 输出：

```json
{ "ok": true, "data": { "hosts": ["wsl-ubuntu", "xchao-ch-01", "..."] } }
```

## 2. 单机查询 CPU 占比（原生模式）

输入：

```bash
mediterranean exec xchao-test-1 'top -bn1 | head -n 8'
```

输出（stdout 原样，无任何包装行；退出码 0）：

```text
top - 10:09:50 up 9 days, 23:29,  0 users,  load average: 0.03, 0.12, 0.34
Tasks: 191 total,   1 running, 190 sleeping,   0 stopped,   0 zombie
%Cpu(s):  1.6 us,  1.6 sy,  0.0 ni, 96.8 id,  0.0 wa,  0.0 hi,  0.0 si,  0.0 st
KiB Mem : 65807104 total, 16625252 free, 16607892 used, 32573960 buff/cache
KiB Swap:        0 total,        0 free,        0 used. 42227776 avail Mem

  PID USER      PR  NI    VIRT    RES    SHR S  %CPU %MEM     TIME+ COMMAND
    1 root      20   0  125876   4016   1112 S   0.0  0.0   1:30.76 systemd
```

再查内存（输入 `mediterranean exec xchao-test-1 'free -m'`，退出码 0）：

```text
              total        used        free      shared  buff/cache   available
Mem:          64264       16226       16223        3281       31814       41230
Swap:             0           0           0
```

## 3. 原生退出码与错误输出

远程命令退出非 0（输入 `mediterranean exec xchao-test-1 'ls /no-such-dir'`）：

- stdout：空
- stderr：
  ```text
  ls: cannot access /no-such-dir: No such file or directory
  ```
- 退出码：`2`（等于远程命令退出码，不再打印 `[remote exit code: 2]`）

主机不存在（输入 `mediterranean exec no-such-host 'uptime'`）：

```text
mediterranean: not found: host 'no-such-host'
hint: run `mediterranean hosts` to list configured hosts
```

退出码：`255`（ssh 风格连接/目标错误码）。

## 4. 批量执行（原生同一条命令）

逗号列表（输入 `mediterranean exec xchao-test-1,xchao-test-2 'uptime'`，退出码 0）：

```text
==> xchao-test-1 <==
 10:09:53 up 9 days, 23:29,  0 users,  load average: 0.03, 0.12, 0.34
==> xchao-test-2 <==
 10:09:53 up 690 days, 23:58,  0 users,  load average: 0.06, 0.16, 0.30
```

通配符（输入 `mediterranean exec 'xchao-test-*' 'hostname'`，退出码 0）：

```text
==> xchao-test-1 <==
xchao-test-1
==> xchao-test-2 <==
xchao-test-2
```

## 5. 策略预演（不连接主机、不执行）

输入 `mediterranean exec xchao-test-1 'rm -rf /' --dry-run`（退出码 0）：

```text
host: xchao-test-1
decision: {"decision":"deny","reason":"递归删除根目录","rule_id":"deny-delete-root"}
would_execute: false
```

输入 `mediterranean exec xchao-test-1 'systemctl restart nginx' --dry-run`（退出码 0）：

```text
host: xchao-test-1
decision: {"decision":"require_confirm","reason":"停止/重启/禁用系统服务","rule_id":"confirm-systemctl"}
would_execute: false
```

批量预演输入 `mediterranean exec xchao-test-1,xchao-test-2 'rm -f /tmp/a.log' --dry-run`（退出码 0）：

```text
xchao-test-1: require_confirm
xchao-test-2: require_confirm
```

## 6. 批量审批流程（本地 mock SSH，无真实影响）

以下由 `test/smoke_cli.py` 端到端覆盖（两台 mock 主机指向本地 mock SSH 服务，命令只被回显）。

第一次执行（输入 `exec mock,mock2 'rm -f /tmp/a.log'`，非交互，退出码 `3`）：

```text
mediterranean: confirmation required (confirm-rm): 删除文件或目录
hosts: mock,mock2
command: rm -f /tmp/a.log
approval_id: <uuid>
approve in the desktop app or run `mediterranean approval approve <uuid>`, then retry the same command with --approval <uuid>
```

审批记录验证：`approval list --pending` 中该请求 `target = "mock,mock2"`、`rule_id = "confirm-rm"`、`command = "rm -f /tmp/a.log"`（一次审批绑定当次精确解析出的主机集合 + 命令 + 规则集合）。

人工批准后重试同一条命令加 `--approval <uuid>`（退出码 `0`）：

```text
==> mock <==
mock: rm -f /tmp/a.log
==> mock2 <==
mock: rm -f /tmp/a.log
```

同一 `approval_id` 再次使用（退出码 `3`，一次性消费）：

```text
mediterranean: approval is invalid: approval '<uuid>' is invalid, expired, already used, or does not match hosts 'mock,mock2' / this exact command / rule 'confirm-rm'
hint: rerun the same command to request a new approval
```

批量远程命令失败测试（输入 `exec mock,mock2 'fail'`，两台都退出 2）：

```text
stdout:
==> mock <==
==> mock2 <==
stderr:
==> mock (stderr) <==
boom
==> mock2 (stderr) <==
boom
退出码: 2
```

## 7. 后续变更：`--json` 已彻底移除

本报告记录的是原生模式改造当轮的测试；后续已按要求移除 CLI 的 JSON 输入输出（`manifest` 自描述除外）与 `module` 子系统/桌面工具箱。原 `--json` 兼容示例已废弃。

```json
{
  "data": {
    "exit_code": 0,
    "host": "xchao-test-1",
    "stderr": "",
    "stderr_total_bytes": 0,
    "stderr_truncated": false,
    "stdout": " 10:10:47 up 9 days, 23:30,  0 users,  load average: 0.01, 0.10, 0.32\n",
    "stdout_total_bytes": 70,
    "stdout_truncated": false
  },
  "error": null,
  "meta": { "elapsed_ms": 458, "timestamp": "...", "version": "1.3.0" },
  "ok": true
}
```

## 8. AI 注入文档瘦身与多客户端检测

新技能文档 `mediterranean agent print --kind skill` 共 1285 字符（文档版本 3），核心内容：

- 单机 `mediterranean exec <主机> '<linux 命令>'`：stdout/stderr 与退出码原生透传；本地连接类错误 255。
- 批量：逗号 / 通配符 / `all`，输出按 `==> 主机 <==` 分块；审批一次覆盖整批。
- 平时直接执行；仅在主机不存在/连接失败时 `mediterranean hosts` 核对。
- 退出码 3/4/255 的处理，以及不传密钥、不修改 known_hosts。
- 不再支持 `--json`，不要求每次先取 `context`，不写 Linux 命令教程。

`agent check` 在本机真实环境（文档仍是旧版本 2）的输出摘要：

```text
installed: true
stale: true
agent_doc_version: 3
command: mediterranean agent setup --target claude,cursor,codex --scope user
on_path: false
on_path_hint: `C:\Users\41361\AppData\Local\Mediterranean\bin` is already in the user PATH registry,
but this terminal/process has not picked it up yet. Reopen the terminal/AI client, or run
`C:\Users\41361\AppData\Local\Mediterranean\bin\mediterranean.exe` directly.
```

说明：自动检测到本机同时存在 `.claude`、`.cursor`、`.codex`，因此新逻辑会一次配置全部三个客户端；新的技能/规则还需在发布/安装新 CLI 后执行 `agent setup`（或由桌面端启动时自动刷新）才会写入本机。

## 9. 自动化测试结果

- `cargo test --workspace`：通过
- `python3 test/smoke_cli.py`：`ALL SMOKE TESTS PASSED`（新增覆盖 `hosts`、原生输出/退出码、批量逗号/通配符/失败聚合、批量审批单次消费与绑定、多客户端自动注入与 stale 检测）
- `python3 test/policy_bruteforce.py`：3662 个用例全部通过
- `cd desktop && npx tsc --noEmit`：0 错误

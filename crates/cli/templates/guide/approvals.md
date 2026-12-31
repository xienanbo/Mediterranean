# 人工审批（approvals）

当策略规则判定为 `require_confirm` 时，必须由人确认。交互终端直接提示 `[y/N]`；非交互调用（AI/脚本）不会被放行，也不会提供 `--yes` 之类的绕过参数。同步等待还是异步返回由调用方（AI）自己决定。

## 流程
1. 非交互调用 `exec`（单台或批量）或 `git switch` 命中 `require_confirm`：
   - 创建一条待审批请求（30 分钟有效），并尝试唤起桌面端审批弹窗（桌面端已运行时聚焦该窗口并立即刷新，未运行时启动它）。
   - **同步等待**：传入 `--wait-approval <秒>`（由调用方决定等待时长），CLI 阻塞轮询待审批状态：
     - 桌面端批准 → 同一进程自动消费审批并继续执行，直接返回命令输出与退出码；
     - 桌面端拒绝 → 退出码 3，stderr 明确说明已被人工拒绝；
     - 等待超时 / 审批过期 → 退出码 3，stderr 给出主机、命令与 `approval_id`，后续仍可 `--approval <id>` 重试（或带 `--approval <id> --wait-approval <秒>` 继续等待）。
   - **异步返回**（不加 `--wait-approval` 或传 0）：立即退出码 3，stderr 形如：
     ```
     mediterranean: confirmation required (confirm-rm): 删除文件或目录
     host: web-1
     command: rm -f /tmp/a.log
     approval_id: <uuid>
     approve in the desktop app or run `mediterranean approval approve <uuid>`, then retry the same command with --approval <uuid>
     ```
   - 批量审批时 `host:` 变为 `hosts: h1,h2`，一次审批绑定当次精确解析出的全部主机 + 命令原文 + 规则集合。
2. 人通过以下任一渠道批准或拒绝：
   - **桌面端**（应用运行时每 2 秒检查待审批请求并弹窗确认；CLI 创建请求时会尝试自动唤起/聚焦桌面端）；
   - **交互终端**：`mediterranean approval approve <approval_id>` 或 `... deny <approval_id>`（展示目标、命令、规则后询问 `[y/N]`；在非 TTY 环境会以 `human_channel_required` 拒绝执行）。
   - 查看：`mediterranean approval list [--pending] [--limit N]`。
3. 异步模式批准后，调用方使用**完全相同**的命令与目标重试并附加 `--approval <approval_id>`：
   - 审批是单次使用的（消费后状态变为 `consumed`），过期、已用或与主机集合/命令/规则不匹配都会返回退出码 3。
   - 任何改写后的命令、或匹配主机集合发生变化，都需要重新申请审批。

## 说明
- 同步等待时 `--wait-approval` 与命令执行超时 `--timeout` 相互独立：前者控制等人工多久，后者控制批准后远程命令最多跑多久（默认 120 秒，0 不限制）。
- 桌面端自身发起的操作仍在当前窗口内直接弹窗确认，不走待审批队列。
- 主机密钥信任（`host_key_error`）不在审批表内：请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <host>` 确认指纹。
- 如果想减少重复确认，请用户在桌面端配置精确的 `policy.toml` 规则（限定主机/标签与命令模式），不要给 AI 提供绕过审批的开关。
- 审批与执行都会写入活动记录：`mediterranean activity list --limit N`（纯文本），桌面端导航「执行记录」同样可见。

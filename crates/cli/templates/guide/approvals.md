# 人工审批（approvals）

当策略规则判定为 `require_confirm` 时，必须由人确认。交互终端直接提示 `[y/N]`；非交互调用（AI/脚本）不会被放行，也不会提供 `--yes` 之类的绕过参数。

## 流程
1. 非交互调用 `exec` 或 `module run` 命中 `require_confirm`：
   - 创建一条待审批请求（默认 5 分钟有效），返回退出码 3：
     ```json
     { "ok": false, "error": { "code": "confirmation_required", "message": "...",
       "retryable": false, "hint": "...",
       "details": { "host": "web-1", "command": "rm -f /tmp/a.log",
                    "rule_id": "confirm-rm", "reason": "删除文件或目录",
                    "approval_id": "<uuid>" } } }
     ```
2. 人通过以下任一渠道批准或拒绝：
   - **桌面端**（应用运行时每 2 秒检查待审批请求并弹窗确认）；
   - **交互终端**：`mediterranean approval approve <approval_id>` 或 `... deny <approval_id>`（展示主机、命令、规则后询问 `[y/N]`；在非 TTY 环境会以 `human_channel_required` 拒绝执行）。
   - 查看：`mediterranean --json approval list [--pending] [--limit N]`。
3. 批准后，调用方使用**完全相同**的主机、命令与规则重试并附加 `--approval <approval_id>`：
   - 审批是单次使用的（消费后状态变为 `consumed`），过期、已用或与主机/命令/规则不匹配都会返回退出码 3、`error.code = approval_invalid`。
   - 任何改写后的命令都需要重新申请审批。

## 说明
- 桌面端自身发起的操作仍在当前窗口内直接弹窗确认，不走待审批队列。
- 主机密钥信任（`host_key_error`）不在审批表内：请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <host>` 确认指纹。
- 如果想减少重复确认，请用户在桌面端配置精确的 `policy.toml` 规则（限定主机/标签与命令模式），不要给 AI 提供绕过审批的开关。
- 审批与执行都会写入活动记录：`mediterranean --json activity list --limit N`，桌面端导航「执行记录」同样可见。

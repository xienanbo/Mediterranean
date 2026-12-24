# 内置模块（modules）

```
mediterranean --json module list
mediterranean --json module run <name> --host <主机> --params '<JSON 对象>' [--approval <id>] [--timeout <秒>]
```

- 先运行 `module list` 查看当前全部模块、说明、风险等级与参数（每个参数有名称、是否必填、默认值和示例）；不要凭猜测传参数。
- 常用模块：`system-overview`（系统概览）、`log-view`（查看日志行）、`files`（列目录/读文件/stat 等动作，由 `params.action` 指定）、`arthas`（Arthas 诊断，注入类命令需确认）、`runtime-snapshot`（进程/运行时快照）。
- 模块内部执行的每条远程命令仍走同一个策略门与确认流程；命中 `require_confirm` 且非交互时返回退出码 3 与 `approval_id`，用同一条 `module run` 命令加 `--approval <id>` 重试。
- `--timeout` 默认 120 秒（`0` 不限制），作用于模块内每条远程命令。
- 模块返回的 `data` 是模块自己的 JSON 结构（见各模块 `module list` 描述与返回示例）；不需要再做文本解析。

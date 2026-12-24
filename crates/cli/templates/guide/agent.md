# AI 接入与自维护文档（agent）

Mediterranean 自带面向 AI 的引导物生成器：引导文档只负责安装二进制，技能、规则与记忆指针由当前版本的二进制生成，避免文档与命令漂移。

## 一键安装（给 AI 和用户）
- 用户只需把仓库地址或 `https://raw.githubusercontent.com/xienanbo/Mediterranean/main/agent/bootstrap.md` 发给 AI。
- `agent/install.ps1`（Windows）：解析最新 release → 下载独立 CLI 包 → 校验 `SHA256SUMS.txt` → 解压到 `%LOCALAPPDATA%\Mediterranean\bin` → 写入用户级 PATH → 自动运行 `agent setup` 与 `agent check`。参数：`-Version <x.y.z>`、`-Target`、`-Scope`、`-SkipSetup`、`-InstallDir`。
- release 同时提供稳定别名 `mediterranean-cli-x64-windows.zip` 与 `SHA256SUMS.txt`，可用 `/releases/latest/download/` 固定 URL 获取。

## 命令
- `mediterranean agent setup [--target claude|cursor|codex|generic] [--scope user|project] [--dry-run] [--root <DIR>]`
  - 省略 `--target` 时自动检测：根目录下存在 `.claude` → `claude`，否则 `.cursor` → `cursor`，否则 `.codex` → `codex`，都没有 → `generic`。
  - `scope` 默认 `user`（`project` 以当前目录为根；`--root` 可覆盖根目录）。
  - `--dry-run` 只返回将创建/更新的文件与字节数，不写磁盘。
  - 生成/更新内容：
    - **规则块**：带 `<!-- mediterranean:begin -->` / `<!-- mediterranean:end -->` 标记，幂等替换；Claude 写入 `CLAUDE.md`，Codex 写入 `AGENTS.md`，Cursor 写入 `.cursor/rules/mediterranean-ops.mdc`。
    - **技能文档**：Claude 写入 `.claude/skills/mediterranean-ops/SKILL.md`；Cursor 合并进 `.mdc`；Generic 写入 `.mediterranean/agent/mediterranean-ops.md`。
    - **记忆指针**：`.mediterranean/agent/memory.md`（只放指针，不放主机/策略等会过期的事实）。
    - **安装状态**：`.mediterranean/agent/state.json`（记录 CLI 版本、文档版本、写入文件、时间）。
  - `user` 范围的 `.` 根是用户主目录；`project` 范围是当前目录。
- `mediterranean agent check [--target ...] [--scope user|project] [--root <DIR>]`
  - 返回 `{ cli_version, agent_doc_version, installed, stale, cli_changed, missing_files, state, command, on_path, on_path_binary }`。
  - `on_path` 表示当前 PATH 中能否解析到 `mediterranean`；为 `false` 时提示用户重开终端或重跑安装脚本。
  - `stale: true` 表示注入文档版本落后于当前 CLI，应重跑返回的 `command`（`mediterranean agent setup --target <target> --scope <scope>`）。
  - CLI 小版本升级但文档版本未变时 `stale: false`、`cli_changed: true`，无需重跑。
- `mediterranean agent print --kind skill|rules|memory|bootstrap`：不写文件，直接输出渲染后的内容（`--json` 时包装为 `{ kind, content }`）。
- `mediterranean agent bootstrap`：输出与仓库 `agent/bootstrap.md` 相同的引导文档。

## 版本
- 命令描述由 clap 反射生成（`manifest`），永远与二进制一致。
- 注入模板随二进制内置，模板有变化时提升 `agent_doc_version`；`agent check` 据此判断是否需要重跑 `setup`。

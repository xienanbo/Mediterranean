# AI 接入与自维护文档（agent）

Mediterranean 自带面向 AI 的引导物生成器：引导文档只负责安装二进制，技能、规则与记忆指针由当前版本的二进制生成，避免文档与命令漂移。技能只描述 Mediterranean 特有的约定（主机目标、批量格式、审批与失败兜底），远程操作本身保持原生 Linux 命令与原生输出。

## 一键安装（给 AI 和用户）
- **桌面端安装包已集成 CLI（不可选择）**：安装/升级桌面端时，安装器与桌面端启动都会用内置 sidecar 执行 `mediterranean agent install --scope user`，自动把 CLI 装到 `%LOCALAPPDATA%\Mediterranean\bin`、写入用户级 PATH，并生成/刷新 AI 技能与规则；如果本机已单独安装更新的 CLI 则保留较新版本并用它刷新配置。
- 自动检测会覆盖本机已存在的所有 AI 客户端（`~/.claude`、`~/.cursor`、`~/.codex`，都不存在时用 `generic`），不再只选其中一个。
- 单独安装 CLI（不装桌面端）：
  - `agent/install.ps1`（Windows）：解析最新 release → 下载独立 CLI 包 → 校验 `SHA256SUMS.txt` → 解压到 `%LOCALAPPDATA%\Mediterranean\bin` → 写入用户级 PATH → 自动运行 `agent setup` 与 `agent check`。参数：`-Version <x.y.z>`、`-Target`、`-Scope`、`-SkipSetup`、`-InstallDir`。
  - 或解压独立 CLI 包后执行 `mediterranean agent install --scope user`。
- 用户也可以把仓库地址或 `https://raw.githubusercontent.com/xienanbo/Mediterranean/main/agent/bootstrap.md` 发给 AI。
- release 同时提供稳定别名 `mediterranean-cli-x64-windows.zip`、`Mediterranean_x64-setup.exe` 与 `SHA256SUMS.txt`，可用 `/releases/latest/download/` 固定 URL 直接下载。

## 命令
- `mediterranean agent install [--install-dir <DIR>] [--target ...] [--scope user|project] [--root <DIR>] [--skip-path] [--skip-setup]`
  - 把当前可执行文件安装到用户目录（默认 `%LOCALAPPDATA%\Mediterranean\bin\mediterranean.exe`；目标位置已有更新版本时保留并改用该版本刷新配置）；相同版本的相同二进制不重复复制。
  - 把安装目录写入当前用户 PATH（Windows 注册表 `HKCU\Environment\Path`，保留原值类型并广播环境变更）。
  - `--target` 支持单个目标、逗号列表或 `all`；省略时检测已存在的 AI 客户端并全部配置。未指定 `--target` 时检查注入状态，仅在未安装、`stale` 或 `cli_changed` 时自动运行 `setup`；指定 `--target` 时总会执行。
  - 结果：`{ cli_version, source, install_dir, installed_path, binary_action(copied|up_to_date|kept_newer|already_installed), installed_cli_version, path_updated, path_present, setup_action(performed|up_to_date|skipped), setup }`。
- `mediterranean agent setup [--target claude|cursor|codex|generic|all|逗号列表] [--scope user|project] [--dry-run] [--root <DIR>]`
  - 省略 `--target` 时自动检测所有已存在的客户端：根目录下存在 `.claude`/`.cursor`/`.codex` 就分别注入；都不存在时注入 `generic`。
  - `scope` 默认 `user`（`project` 以当前目录为根；`--root` 可覆盖根目录）。
  - `--dry-run` 只返回将创建/更新的文件与字节数，不写磁盘。
  - 生成/更新内容：
    - **规则块**：带 `<!-- mediterranean:begin -->` / `<!-- mediterranean:end -->` 标记，幂等替换；Claude 写入 `CLAUDE.md`，Codex 写入 `AGENTS.md`，Cursor 写入 `.cursor/rules/mediterranean-ops.mdc`。
    - **技能文档**：Claude 写入 `.claude/skills/mediterranean-ops/SKILL.md`；Cursor 合并进 `.mdc`；Generic 写入 `.mediterranean/agent/mediterranean-ops.md`。
    - **记忆指针**：`.mediterranean/agent/memory.md`（只放指针，不放主机/策略等会过期的事实）。
    - **安装状态**：`.mediterranean/agent/state.json`（记录 CLI 版本、文档版本、目标、写入文件、时间）。
  - `user` 范围的 `.` 根是用户主目录；`project` 范围是当前目录。
- `mediterranean agent check [--target ...] [--scope user|project] [--root <DIR>]`
  - 返回 `{ cli_version, agent_doc_version, installed, stale, cli_changed, missing_files, state, command, on_path, on_path_binary, on_path_hint }`。
  - `on_path` 表示当前 PATH 中能否解析到 `mediterranean`；为 `false` 时 `on_path_hint` 会说明是“注册表 PATH 已写入但当前终端未刷新”还是“PATH 未配置”，并给出直接可执行路径。
  - `stale: true` 表示注入文档版本落后于当前 CLI、文件缺失或出现新的 AI 客户端，应重跑返回的 `command`（`mediterranean agent setup --target <targets> --scope <scope>`）。
  - CLI 小版本升级但文档版本未变时 `stale: false`、`cli_changed: true`，无需重跑。
- `mediterranean agent print --kind skill|rules|memory|bootstrap`：不写文件，直接输出渲染后的内容。
- `mediterranean agent bootstrap`：输出与仓库 `agent/bootstrap.md` 相同的引导文档。

## 版本
- 命令描述由 clap 反射生成（`manifest`），永远与二进制一致。
- 注入模板随二进制内置，模板有变化时提升 `agent_doc_version`；`agent check` 据此判断是否需要重跑 `setup`。

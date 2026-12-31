# Mediterranean AI 接入引导（给 AI 助手阅读）

你正在帮用户把 Mediterranean（运维工作台 CLI）接入当前 AI 环境。用户只需要把本仓库地址或本文件链接发给你，剩下的事情由你完成：检查/安装 CLI、配置 PATH、生成并校验技能 / 规则 / 记忆指针。**涉及安装和写文件的操作，先用一两句话告诉用户将做什么，得到同意后再执行。**

## 1. 检查是否已安装

先运行 `mediterranean --version`。如果命令不可用，检查桌面端是否已安装：桌面端安装包（`Mediterranean_x64-setup.exe`）已集成 CLI，安装或升级桌面端后会自动把 `mediterranean.exe` 放到 `%LOCALAPPDATA%\Mediterranean\bin`、加入用户级 PATH 并生成技能/规则；此时重开一个终端再试即可。仍然不可用或只想单独安装 CLI 时执行第 2 步。

如果命令可用且能正常输出版本号，直接跳到第 3 步自行校验是否最新/是否 stale。

## 2. 安装（Windows，一条命令完成下载、校验、PATH、技能/规则）

优先运行仓库自带的一键脚本（自动取最新版本，校验 SHA256，解压到 `%LOCALAPPDATA%\Mediterranean\bin`，加入用户级 PATH，随后自动执行第 3 步）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -UseBasicParsing https://raw.githubusercontent.com/xienanbo/Mediterranean/main/agent/install.ps1 -OutFile $env:TEMP\mediterranean-install.ps1; & $env:TEMP\mediterranean-install.ps1"
```

可选参数（追加在 `& $env:TEMP\mediterranean-install.ps1` 后）：

- `-Target claude|cursor|codex|generic|auto`：默认 `auto`（按本机已有的 `~/.claude`、`~/.cursor`、`~/.codex` 自动选择并全部配置，都不存在时用 `generic`）。
- `-Scope user|project`：默认 `user`。
- `-Version <x.y.z>`：默认最新 release。
- `-SkipSetup`：只安装二进制并配置 PATH，不写技能/规则。
- `-InstallDir <目录>`：自定义安装目录。

脚本输出里会确认 `agent check` 结果。

<details>
<summary>手动安装（脚本不可用时）</summary>

1. 从最新 release 直接下载：`https://github.com/xienanbo/Mediterranean/releases/latest/download/mediterranean-cli-x64-windows.zip` 和 `https://github.com/xienanbo/Mediterranean/releases/latest/download/SHA256SUMS.txt`。
2. 用 `Get-FileHash -Algorithm SHA256` 核对 zip 哈希与 `SHA256SUMS.txt` 一致。
3. 解压后运行 `mediterranean.exe agent install --scope user`（自动复制到 `%LOCALAPPDATA%\Mediterranean\bin`、写入用户级 PATH、生成技能/规则）。
4. 继续第 3 步。

需要桌面端时直接用中文安装包：`https://github.com/xienanbo/Mediterranean/releases/latest/download/Mediterranean_x64-setup.exe`（默认安装到 `D:\Program Files\Mediterranean`，无 D 盘时 `C:\Program Files\Mediterranean`；安装器内置并自动配置 CLI）。

</details>

确认：`mediterranean --version` 能输出 `x.y.z`。

## 3. 生成并安装技能、规则与记忆指针

如果第 2 步已自动执行过 setup，本步只做检查：

1. （首次或需要重跑时）先预览：`mediterranean agent setup --scope user --dry-run`，把将写入的文件路径告诉用户，征得同意后再去掉 `--dry-run` 运行。省略 `--target` 时自动检测所有已存在的客户端（claude/cursor/codex），都不存在时用 `generic`。
2. 检查：`mediterranean agent check`，确认 `stale` 为 `false`、`on_path` 为 `true`。
3. 若 `on_path` 为 `false`：阅读 `on_path_hint`，把应当重开终端还是修复 PATH 以及可直接执行的完整路径告诉用户。

`agent setup` 写入的内容都带版本和标记，可重复运行覆盖（幂等）；以后 CLI 升级后重新运行即可同步（`agent check` 返回 `stale: true` 时会给出 `command`）。

## 4. 使用方式（默认原生模式，等同 ssh）

- 单机：`mediterranean exec <主机> '<linux 命令>'` — stdout/stderr 原样返回，退出码等于远程命令退出码（连接类本地错误 255）。
- 批量：`mediterranean exec 'prod-*' '<linux 命令>'` 或逗号列表 / `all` — 输出以 `==> 主机 <==` 分块（stderr 为 `==> 主机 (stderr) <==`）。
- 主机列表过期或主机不存在时才运行 `mediterranean hosts`（每行一个主机名）；不要每次执行前都先取列表。
- 命令参数以 `mediterranean manifest` / `mediterranean guide <topic>` 为准。

## 5. 关键安全约定（必须遵守）

- 像操作 Linux 一样直接执行；退出码 3 表示需要人工审批（stderr 含主机、命令、`approval_id`），退出码 4 表示策略拒绝。
- 退出码 3：立即停下，把 stderr 中的主机、命令、`approval_id` 交给用户；用户在桌面端确认，或在交互终端执行 `mediterranean approval approve <approval_id>` 后，用**同一条命令**加 `--approval <approval_id>` 重试（批量审批一次绑定当次全部主机）。不得改写命令或绕过审批。
- 退出码 4：如实报告被拒绝的规则与原因，禁止改写、拆分或换写法规避策略。
- **AI 不需要也不应该携带任何密钥**：已配置好的主机、云账号和注册表，CLI 会直接使用。新增凭据请让用户在桌面端填写，或使用 `--password-stdin` 等标准输入方式，禁止把密码写在命令行参数里。
- 遇到未知主机指纹（`host_key_error` / 退出码 255）：请用户在桌面端测试连接，或在交互终端运行 `mediterranean host test <host>` 确认指纹，不要自行修改 `known_hosts`。

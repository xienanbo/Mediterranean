# Mediterranean

> 面向不熟悉 Linux 的后端/年轻程序员的跨平台可视化运维工作台：把 SSH、查日志、Arthas、云资源、Nacos、架构拓扑和预警收进一个桌面应用。

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

## 下载安装

> 点击文件名即可直接下载安装包（链接为 GitHub Releases 的稳定别名，始终指向最新版本）。

| 安装包 | 说明 |
|---|---|
| [Mediterranean_x64-setup.exe](https://github.com/xienanbo/Mediterranean/releases/latest/download/Mediterranean_x64-setup.exe) | **Windows 10/11 x64 完整安装包（桌面端 + CLI）**：中文安装向导，默认所有用户安装（需要管理员权限），默认安装到 `D:\Program Files\Mediterranean`（没有 D 盘时自动装到 `C:\Program Files\Mediterranean`，安装向导中可修改）。**安装 GUI 即同时安装并配置 CLI（不可选择）**：自动把内置 CLI 放到 `%LOCALAPPDATA%\Mediterranean\bin`、写入用户级 PATH，并生成 AI 技能与规则 |
| [mediterranean-cli-x64-windows.zip](https://github.com/xienanbo/Mediterranean/releases/latest/download/mediterranean-cli-x64-windows.zip) | **仅 CLI（可单独安装/更新）**：免管理员，解压后运行 `mediterranean agent install --scope user` 即可安装到 `%LOCALAPPDATA%\Mediterranean\bin`、写入用户级 PATH 并配置 AI 技能/规则；也可使用 [agent/install.ps1](agent/install.ps1) |
| [SHA256SUMS.txt](https://github.com/xienanbo/Mediterranean/releases/latest/download/SHA256SUMS.txt) | 上述安装包与 CLI zip 的 SHA256 校验和 |

- **自动更新**：桌面端每次启动自动检测 GitHub Release 上的新版本，发现更新后后台下载、自动安装并重启；更新包经过内置公钥签名校验。桌面端安装/启动/自动更新时都会同步内置 CLI、PATH 与 AI 技能/规则（若本机已单独安装更新的 CLI，则保留较新版本并用它刷新配置）。
- **具体版本文件名**：安装包为 `Mediterranean_<版本>_x64-setup.exe`，独立 CLI 为 `mediterranean-cli-<版本>-x64-windows.zip`；`latest/download/` 下同时提供不带版本号的稳定别名。
- **版本号规则**：`vMAJOR.MINOR.PATCH` 分别对应大更新、一般更新、小优化（首个正式版 `v1.0.0`，当前源码版本 `v1.4.0`）

## 让 AI 接入（开箱即用）

- **已安装桌面端**：安装包已集成 CLI，安装后会自动完成 CLI 安装、用户级 PATH 与技能/规则生成，无需再单独安装；重开终端即可直接使用 `mediterranean`。
- **单独安装 CLI**：把本仓库地址发给 AI 助手（Claude Code / Cursor / Codex 等）即可，它会读取引导文档并征得你同意，然后一键完成下载、SHA256 校验、安装 CLI、写入用户级 PATH，并生成对应的技能、规则与记忆指针；也可以直接下载上面的 CLI zip。
- 引导文档：[agent/bootstrap.md](agent/bootstrap.md)（原始链接：<https://raw.githubusercontent.com/xienanbo/Mediterranean/main/agent/bootstrap.md>）
- 一键安装脚本：[agent/install.ps1](agent/install.ps1)（自动取最新 release、校验哈希、装到 `%LOCALAPPDATA%\Mediterranean\bin`、配置 PATH、执行 `agent setup` + `agent check`）
- 核心机制：`mediterranean agent install/setup/check` 安装并生成与当前 CLI 版本匹配的注入物（自动覆盖本机已存在的 Claude / Cursor / Codex 等全部 AI 客户端）；`mediterranean manifest` / `guide` / `context` 提供运行时自描述；高风险命令必须由人在桌面端或交互终端批准（`approval_id` 一次性绑定主机集合与命令），AI 不需要也不应携带任何密钥。
- CLI 直接调用（贴近原生 ssh / Linux）：`mediterranean exec <主机> '<Linux 命令>'`，stdout/stderr 与退出码保持远程原样；批量用逗号、通配符或 `all`：`mediterranean exec 'xchao-prod-*' 'df -h /'`；主机不存在时再用 `mediterranean hosts` 核对最简主机名列表。CLI 不再支持 `--json` 输入输出（`manifest` 自描述除外）；需要管道失败传播时可用 `--pipefail`。

## 重要链接

| 链接 | 说明 |
|---|---|
| [产品理念与方向](docs/product.md) | 面向有产品思维的研发：为什么做、往哪走、判断标准 |
| [技术架构](docs/architecture.md) | 面向纯研发：架构分层、技术选型、代码约定、发布流程 |
| [Issues](https://github.com/xienanbo/Mediterranean/issues) | 问题反馈与需求 |
| [CLI 自描述清单](manifest/mediterranean.manifest.json) | AI / 脚本调用契约（命令树、参数、风险等级、退出码、示例） |
| [AI 接入引导](agent/bootstrap.md) | 发给 AI 助手的安装与技能/规则生成说明 |
| [更新记录](release-notes/v1.4.0.md) | 最新版本变化说明 |

## 核心功能

- **工作台**：主机管理（导入 `~/.ssh/config`、批量编辑）、多会话 SSH 终端、快速执行。
- **云平台**：阿里云 / 华为云 / 腾讯云账号统一接入；ECS 与云硬盘、EIP、ELB、RDS、Redis、RocketMQ、VPC 等扩展资源；实例与账单同步，自动关联云上主机。
- **注册配置中心**：Nacos 连接管理，多命名空间/分组服务与实例、配置内容查看与检索。
- **架构视图**：纵向单页拓扑，把云资源、Nacos 服务与主机放在一张图里；支持实时指标、流量连线、SSH 内部信息、筛选、缩放与概览图。
- **预警中心**：Webhook / 飞书机器人；策略拦截、主机密钥异常、云实例变更、注册中心健康变化自动触发，支持规则与冷却去重。
- **全局消息中心**：所有页面的提示、告警、可交互消息统一汇总，已读/未读、按页面跳转、历史持久化与分页、「本次使用不再提示」。
- **CLI（贴近原生 Linux）**：同一套核心能力提供命令行入口 `mediterranean`；`exec` 像 ssh 一样透传 Linux 命令的 stdout/stderr 与退出码，支持单机与批量（逗号/通配符/`all`，按 `==> 主机 <==` 分块），并提供 `hosts` 最简主机列表；CLI 不再支持 JSON 输入输出（`manifest` 自描述除外）。另有命令自描述 manifest、主题指南 guide、实时上下文 context、AI 接入物生成 agent；桌面端安装包已集成 CLI，安装 GUI 即自动安装并配置 CLI。
- **发版与代码**：接入 Jenkins（多环境共用，任务名 `<service>-<env>`）查看最近构建/成功/失败与提交；登记本机 Git 仓库后定时 fetch（干净分支自动快进），可按环境一键切换到「Jenkins 最后一次成功发布」对应的 commit（detached HEAD，写操作人工确认并写入执行记录）。
- **安全文档**：`jenkins`/`git` CLI 与 AI 调用同样走操作策略门（`git switch` 需人工审批，`--discard` 独立规则），Jenkins Token 存加密库且不暴露给 AI。

## 安全性

- **凭据本地加密**：SSH 密码/私钥口令、云 AK/SK、Nacos 与通知密钥保存在本地加密库（XChaCha20-Poly1305），主密钥由系统钥匙串托管，不以明文落库。
- **主机密钥校验**：首次连接必须确认主机指纹；指纹变化直接阻断，绝不静默覆盖。
- **高危命令拦截**：所有程序化执行（CLI、快速执行）统一经过策略门——内置 deny 规则直接拒绝，高危/不确定命令必须人工确认；支持 `policy.toml` 自定义规则，并识别常见 shell 混淆。
- **AI 操作可管可控**：非交互调用命中需确认命令时，只能返回待审批的 `approval_id`；必须由人在桌面端弹窗或交互终端 `mediterranean approval approve` 批准，再以 `--approval` 一次性重试同一条命令；所有执行、拦截与确认记录在桌面「执行记录」中可查；新增凭据支持 stdin 输入，避免明文进入命令行参数。
- **本地优先**：数据只保存在本机数据目录（默认 `%APPDATA%\Mediterranean\Mediterranean\data`），不上传云端、无遥测；仅在你主动操作时访问目标主机、云厂商 API 与 Nacos。
- **更新包验签**：自动更新只接受本仓库 GitHub Release 发布、且通过内置公钥验签的安装包。

## 文档

- [产品理念与方向](docs/product.md)
- [技术架构与代码约定](docs/architecture.md)
- [CLI 原生模式与批量执行测试报告](docs/cli-native-test-report.md)
- 许可证：[MIT](LICENSE)

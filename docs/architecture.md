# Mediterranean 技术架构与代码约定

> 面向纯研发人员：架构分层、核心流程、技术选型、代码约定、构建发布与自动更新。
> 用户向说明见 [README](../README.md)，产品理念与方向见 [product.md](product.md)。

## 1. 目标与边界

- **背景**：需要一款比 Xshell 更友好、面向不熟悉 Linux 的后端/新手程序员的跨平台运维工作台；日常围绕查日志、访问 Arthas、下载日志等运维操作，同时能作为工具被 AI Agent 灵活调用。
- **目标**：Rust 跨平台桌面端（Tauri 2）+ CLI，核心分层松耦合；凭据加密、主机密钥校验、高危命令拦截与人工确认；后续可插拔扩展云平台（阿里云/华为云/腾讯云）、注册中心（Nacos）、预警推送（webhook/飞书）、架构视图与 Shell 程序模块。
- **边界**：自身不集成 AI，不提供 MCP/HTTP 标准化接口，仅提供 `CLI + JSON + 自描述文件`；AI 侧自行抽象 skill/脚本。连接模式为本机直连 SSH（凭据存本地加密库）。

## 2. 分层与依赖方向

```
壳层（desktop/Tauri UI、CLI）
        │  只依赖 application
        ▼
application（用例编排、事件总线、策略门、主机密钥校验策略）
        │
        ├── domain（纯数据模型，无 I/O）
        └── ports（trait 契约）
                    ▲
                    │ 实现
adapters：adapter-store / adapter-vault / adapter-policy / adapter-ssh
组合根：bootstrap（装配各 adapter → App）
```

依赖规则：
- `application` / `domain` / `ports` 不依赖任何具体 adapter；
- 壳层（CLI、desktop）通过 `bootstrap::build_app` 获得 `Arc<App>`，不直接碰 adapter；
- 新增云厂商/注册中心/通知通道/Shell 模块 = 新建 adapter crate，在 `ports` 定义 trait、`bootstrap` 装配即可，不改核心。

### Crate 职责

| Crate | lib 名 | 职责 | 关键依赖 |
|---|---|---|---|
| `crates/domain` | `domain` | `Host`、`AuthMethod`、`KnownHost`、`ModuleInfo/ModuleParam`、`PolicyRule/Effect/Decision/CheckInput`、`OperationRule/CheckInput`、`ApprovalRequest`、`ActivityRecord`、`JenkinsServer/JenkinsJob`、`GitRepo`、`DomainEvent` | serde、uuid、chrono |
| `crates/ports` | `ports` | `HostRepository`、`KnownHostsStore`、`CredentialVault`、`PolicyEngine`（命令规则 + `evaluate_operation` 操作规则）、`Transport`、`HostKeyVerifier`、`HostKeyApprover`、`Confirmer`、`EventSink`、`MessageStore`、`ApprovalStore`、`ActivityStore`、`JenkinsApi`/`JenkinsStore`、`GitOps`/`GitRepoStore`、`PortError` | async-trait、tokio、thiserror |
| `crates/application` | `application` | `App` 用例：`hosts/exec/open_shell/check_policy/policy_rules/vault_*/known_hosts/import_ssh_config/cloud/registry/architecture/alert/message/approval/activity/jenkins/git`；按领域拆分子模块：`architecture/{mod,graph,config_edges,runtime,snapshot}.rs`（架构图用例入口、纯拓扑构图、Nacos 配置引用推导、云监控+SSH 运行时流量、主机只读快照采集）；`KnownHostsVerifier`；`EventBus`（broadcast）；ssh config 解析器。`exec.rs` 提供 `ExecOptions{approval_id, timeout, actor}` 与批量执行 `exec_commands_batch`；`operation.rs` 是 git/jenkins 等非 SSH 操作共用策略门与审批流程；`approval.rs` 负责人工审批与活动记录 | domain、ports、tokio、directories、tracing |
| `crates/adapter-store` | `adapter_store` | `SqliteStore`：SQLite（sqlx）实现 `HostRepository`、`KnownHostsStore`、`CloudStore`（账号/实例/扩展资源/费用）、`RegistryStore`（源/实例/配置）、`AlertStore`（渠道/规则/历史/冷却）、`MessageStore`（消息中心持久化与分页）、`ApprovalStore`（人工审批单）、`ActivityStore`（执行活动记录）、`JenkinsStore`（服务器/任务缓存）、`GitRepoStore`（本地仓库登记/拉取状态） | sqlx(sqlite, runtime-tokio) |
| `crates/adapter-vault` | `adapter_vault` | `FileVault`：`vault.bin` 加解密，主密钥由 `keyring` 托管；每次读写获取跨进程文件锁 `vault.lock` 并从磁盘重载，避免桌面端与 CLI 并发写入丢更新 | chacha20poly1305、keyring、rand、base64 |
| `crates/adapter-policy` | `adapter_policy` | `TomlPolicy`：主机命令内置规则 + `policy.toml` 自定义规则（命令视图归一化：去引号/转义、`$IFS`、分隔符拆分、包装器剥离、嵌套 shell 递归、路径 basename）；另有独立操作规则族（`builtin_operation_rules` + `[[operation_rules]]`，按 `operation` 区分 `git`/`jenkins`） | regex、toml |
| `crates/adapter-jenkins` | `adapter_jenkins` | `HttpJenkins`：Jenkins JSON API（Basic username+API token，可选跳过 TLS 校验），根/文件夹任务递归展平，最近构建解析参数/lastBuiltRevision/changeSet/触发人 | reqwest、serde_json |
| `crates/adapter-git` | `adapter_git` | `SystemGit`：调用系统 `git -C <path>`（`GIT_TERMINAL_PROMPT=0`）：状态、fetch --prune、干净分支 fast-forward、解析/切换 detached commit、最近提交 | tokio |
| `crates/adapter-ssh` | `adapter_ssh` | `SshClient`：russh 连接/认证/exec/PTY shell；`check_server_key` 回调 `HostKeyVerifier` | russh 0.66（ring 后端）、tokio |
| `crates/adapter-cloud-common` | `cloud_common` | HTTP 客户端、RFC3986 编码、SHA/HMAC/base64 工具 | reqwest(rustls)、hmac、sha2、sha1、hex |
| `crates/adapter-cloud-aliyun` | `adapter_cloud_aliyun` | `AliyunCloud`：RPC HMAC-SHA1；ECS DescribeInstances/DescribeRegions + BSS QueryAccountBill | reqwest、serde_json、uuid |
| `crates/adapter-cloud-huawei` | `adapter_cloud_huawei` | `HuaweiCloud`：SDK-HMAC-SHA256；IAM 取 project_id + ECS servers/detail + BSS res-fee-records | reqwest、serde_json、hex |
| `crates/adapter-cloud-tencent` | `adapter_cloud_tencent` | `TencentCloud`：TC3-HMAC-SHA256；CVM DescribeInstances + Billing DescribeBillSummaryByProduct | reqwest、serde_json、hex |
| `crates/adapter-registry-nacos` | `adapter_registry_nacos` | `NacosRegistry`：v1 OpenAPI 登录鉴权、catalog/services 分页、instance/list、config 分页；解析 v1/v2 hosts | reqwest、serde_json |
| `crates/adapter-notify` | `adapter_notify` | `WebhookNotifier`（JSON + HMAC-SHA256 签名头）、`FeishuNotifier`（文本消息 + 可选 timestamp/sign 签名校验） | reqwest、serde_json、hex |
| `crates/bootstrap` | `bootstrap` | 数据目录定位、目录初始化、装配 `App` | 上述全部 + directories |
| `crates/scheduler` | `scheduler` | 通用后台任务调度：`Schedule`（Interval/DailyAt/OnceAfter）、`Gating`（Always 或按 UI 上下文 active/inactive/hidden 取周期、切页立即刷新 + min_gap）、单飞合并、超时、失败指数退避、依赖任务触发、任务状态快照与状态事件；不依赖 Tauri/application | tokio、serde、serde_json、chrono |
| `crates/cli` | 二进制 `mediterranean` | clap 命令解析、纯文本/原生输出、退出码、TTY 提示、自描述 manifest 生成、主题指南 `guide`、实时上下文 `context`、AI 接入物生成 `agent setup/check/print/bootstrap`、人工审批 `approval`、活动记录 `activity`、密钥 stdin 输入 | clap、serde_json、directories |
| `desktop/src-tauri` | `mediterranean_desktop_lib` | Tauri 命令（消息中心持久化、待审批队列 `list_pending_approvals`/`respond_approval`、活动记录 `list_activity`、Jenkins 服务器/任务/构建、Git 仓库登记/状态/日志/switch、调度控制 `set_ui_context`/`trigger_task`/`scheduler_status`）、会话管理、确认弹窗桥接、事件通道转发；`scheduler_tasks.rs` 注册所有定时任务（审批通知轮询、活动记录、Git fetch、云资产/费用、注册中心、Jenkins、GitLab、架构运行时）并监听 `scheduler://task-state`；待审批请求同步到系统通知（摘要 + 允许执行/拒绝按钮，点击通知聚焦窗口并定位对应审批弹窗）；集成 tauri-plugin-updater / tauri-plugin-process / tauri-plugin-single-instance / tauri-plugin-notification | tauri 2、mediterranean-scheduler、tauri-plugin-updater 2、tauri-plugin-process 2、tauri-plugin-single-instance 2、tauri-plugin-notification 2.6 |

## 3. 核心流程

### 3.1 程序化命令执行（策略门）

```
CLI(exec) / GUI exec_command / AI
        │
        ▼
App::exec_command_with_options(host_ref, session, command, ExecOptions{approval_id, timeout, actor})
  1. resolve_host（先按 id 再按 name）
  2. PolicyEngine.evaluate(PolicyCheckInput{command, host_name, host_tags})
       ├─ Deny          → PolicyDenied 事件 + 告警 + 活动记录 → AppError::PolicyDenied（CLI 退出 4）
       ├─ RequireConfirm
       │    ├─ 带 approval_id → 校验并原子消费（kind=exec、目标主机名、命令原文、规则 ID 一致、未过期未用）
       │    │                   ├─ 通过 → 继续
       │    │                   └─ 失败 → AppError::ApprovalInvalid（CLI 退出 3）
       │    └─ 无 approval_id → Confirmer.confirm(...)
       │                         ├─ Approved   → 继续
       │                         ├─ Denied     → AppError::ConfirmationDenied（退出 3）
       │                         └─ Unavailable → 创建待审批请求 ApprovalStore（30 分钟有效）
       │                                          → AppError::ConfirmationRequired{host, command, rule_id, approval_id}（退出 3）
       └─ Allow         → 继续
  3. build_target：从 Vault 取密码/私钥口令，组装 SshTarget
  4. Transport::exec / exec_in_session（受 ExecOptions.timeout 限制）→ stdout/stderr/exit_code
  5. CommandExecuted 事件 + 活动记录（actor=cli/desktop/internal）
```

- 策略评估顺序：任一匹配的 `deny` 规则立即拒绝；否则取首个匹配的 `require_confirm`；否则允许。
- 规则匹配视图：`TomlPolicy::evaluate` 先由原始命令派生命令视图——原始文本、去引号/反斜杠转义与 `${IFS}`/`$IFS` 归一化文本、ANSI-C `$'\x..'` 解码、按 `; && || | & ()` 与换行拆分的简单命令、无空格重定向分词（`rm</dev/null` → `rm < /dev/null`、`2>&1` 保持一体）、花括号展开（`{rm,-rf,/}` → `rm -rf /`）、空变量/参数展开/命令替换/反引号内容移除后的拼接视图（`r$@m`/`r$(u)m`/`r``m` → `rm`）、嵌套 `$(...)` 解包、剥离环境变量赋值/控制关键字/重定向/包装器（`sudo env nohup nice ionice timeout xargs command exec doas pkexec runuser busybox unshare nsenter taskset chroot flock ...`）后的命令、递归展开 `sh -c`/`bash -lc`/`eval`/`su -c`/shell here-string 的内部命令、可执行路径 basename（`/sbin/reboot` → `reboot`）。内置规则锚定简单命令位置，`policy.toml` 自定义规则也在这些视图上评估。
- 内置规则：10 条 deny + 32 条 require_confirm（含 `confirm-find-delete`、`confirm-inline-interpreter`、`confirm-eval`、`confirm-shell-dynamic`、`confirm-shell-stdin`、`confirm-dynamic-command`、`confirm-command-substitution`、`confirm-param-substring`、`confirm-awk-system`、`confirm-sed-exec`、`confirm-pipe-to-interpreter`、`confirm-pipe-to-shell`、`confirm-download-and-run`、`confirm-glob-command`、`confirm-tar-hook`、`confirm-source`）。
- 规则 `hosts`：空 = 全部主机；`tag:<x>` 匹配主机标签；其他值匹配主机名或标签。
- 交互式 GUI 终端（`open_shell`）是人工直连会话，不走命令策略门；主机密钥校验对所有连接生效。

### 3.2 主机密钥校验（KnownHostsVerifier）

```
SSH 握手 → russh check_server_key(fingerprint=SHA256:...)
        │
        ▼
KnownHostsVerifier::verify(host, port, fingerprint)
  - 已记录且一致          → 信任
  - 已记录但不一致        → Err(HostKey "mismatch ...")   // 绝不覆盖记录
  - 未记录 → HostKeyApprover.approve_new_key
               ├─ true  → 保存指纹 → 信任
               └─ false → Err(HostKey "unknown host key ...")
        │
        ▼
adapter-ssh 捕获拒绝原因：若 verifier 返回 Err，连接失败映射回 PortError::HostKey(原始原因)
```

- CLI 的 `HostKeyApprover`：stdin 是 TTY 才提示 `[y/N]`，否则返回错误（不信任）。
- 桌面端 `DesktopPrompts`：通过 Tauri 事件 `prompt://request` 弹出确认框，180s 超时默认拒绝。

### 3.3 触发式执行（确认弹窗）与人工审批队列

- 端口 `Confirmer::confirm(ConfirmRequest{host_name, command, rule_id, reason}) -> ConfirmOutcome`。
- CLI：TTY 交互 `y/N`；非 TTY → `Unavailable`。
- 桌面端：`DesktopPrompts` 发送 `prompt://request {id, kind, title, message}`，前端监听后调用 `respond_prompt(id, approved)` 回填 oneshot（桌面端自身发起的操作）。

**非交互调用的审批 broker（v1.1.0）**：
- 非交互调用（AI/脚本）命中 `require_confirm` 时，应用层创建 `ApprovalRequest` 写入 SQLite `approvals` 表（`kind=exec`、`target=解析后的主机名`、`command=命令原文`、`rule_id`、`reason`、`status=pending`、`expires_at=now+1800s`），返回 `AppError::ConfirmationRequired`；CLI 在原生 stderr 中输出主机（或批量 `hosts`）、命令与 `approval_id`（退出码 3）。
- CLI 创建待审批请求后会 best-effort 唤起桌面端（`desktop_exe_path.txt` 记录安装路径，`--approval-notify` 启动；桌面端用 `tauri-plugin-single-instance` 聚焦已有窗口并广播 `approval://refresh`）。`exec` / `git switch` 支持 `--wait-approval <秒>`：同步轮询审批状态，批准后自动消费并继续执行（同一次调用返回远程输出/退出码），拒绝或超时返回退出码 3；省略该参数保持异步退出码 3 + `--approval <id>` 重试。等待时长与远程命令 `--timeout` 相互独立，由 AI 调用方决定。
- 批量执行（`exec <hosts|glob|all> '<command>'`）：`App::exec_commands_batch` 先对全部目标做策略预检（任一 deny 则整批拒绝、不执行；任一 require_confirm 则整批只创建一条审批），审批 `target` 为按解析顺序逗号连接的全部主机名、`rule_id` 为去重排序后的规则签名（多规则以逗号连接），重试时主机集合、命令或规则集合任一变化即失效；通过后以有界并发（`DEFAULT_BATCH_PARALLEL=8`）执行并按输入顺序返回结果。
- 人类决策通道只有两个：
  1. 桌面端轮询 `list_pending_approvals`（2 秒；收到 `approval://refresh` 时立即刷新）弹窗展示目标/命令/规则/approval_id，调用 `respond_approval(id, approved)`，应用层 `approve_approval`/`deny_approval` 以 `via=desktop` 写入决定；多个窗口并发处理同一审批时只有一个能成功，其余窗口将其视为已处理并刷新列表；同时把每条待审批请求同步为系统通知（标题 + 目标/命令/规则摘要，「允许执行」「拒绝」按钮；`tauri-plugin-notification` action types），点击通知本体（`tap`）会聚焦主窗口并广播 `approval://focus` 定位该审批弹窗，点击按钮直接写决定并刷新列表；
  2. `mediterranean approval approve|deny <id>`：要求 stdin 是交互 TTY（否则返回 `human_channel_required`），展示明细后二次确认，以 `via=tty` 写入决定。
- 调用方带 `--approval <id>` 重试同一条命令时，`ApprovalStore::consume_approval` 在单条 UPDATE 中原子校验 `status='approved'`、`consumed_at IS NULL`、未过期、且 `kind/target/command/rule_id` 完全一致并置为 `consumed`（一次性）。
- `mediterranean exec --dry-run` / `policy check` 可预演；`exec --timeout`（默认 120s，0 不限）超时返回 `timeout` 错误。
- 原生 exec 模式（默认，近似 ssh）：CLI 位置参数 `exec <TARGET> '<linux 命令>'`（兼容旧 `--host/--cmd`），TARGET 支持单主机、逗号列表、主机名通配符与 `all`；单机 stdout/stderr 原样透传且进程退出码等于远程退出码（本地连接/主机/主机密钥/超时错误 255、审批 3、策略拒绝 4、参数 2）；批量按主机分块 `==> host <==`（stderr 块 `==> host (stderr) <==`），全部成功 0，否则返回非 0 退出码/255。CLI 不再支持 `--json` 输入输出（`manifest` 自描述保留 JSON）。`exec --pipefail` 在策略评估原始命令后，以 `bash --noprofile --norc -o pipefail -c` 包装远程执行（单机/批量均支持），远端缺少 bash 时 stderr 给出明确提示。策略引擎对只读命令替换递归评估子命令：仅当子命令与外层均 allow 且替换不在命令名位置时放行，其他情况维持 deny/require_confirm。
- 活动记录：`exec` / `exec_failed` / `policy_denied` / `confirmation_required` / `confirmation_denied` / `approval_invalid` 以 best-effort 写入 `activity` 表（`actor` 由 `ExecOptions.actor` 决定，CLI 为 `cli`、桌面端为 `desktop`），桌面端「执行记录」视图与 `mediterranean activity list` 可见。
- 说明：审批与策略门是防误操作与人类确认机制，不是防恶意同用户 AI 的密码学边界（同用户进程仍可改本地文件）；活动记录与审批队列用于让 AI 行为可见、可控。

### 3.4 交互式终端（desktop）

```
React(xterm.js)
  channel = new Channel<ShellEvent>()
  invoke("open_shell", {hostId, cols, rows, onEvent: channel}) → session_id
  term.onData → invoke("write_session", {sessionId, data})
  term.onResize → invoke("resize_session", {sessionId, cols, rows})
  invoke("close_session", {sessionId})
        │
        ▼
Tauri: App::open_shell → SshClient::open_shell
  russh: channel_open_session → request_pty(xterm-256color) → request_shell
  channel.split() → (read_half, write_half)
  tokio::spawn select! { read_half.wait() → output_tx ; input_rx → write_half.data_bytes/window_change/close }
  output 任务 → on_event.send(ShellEvent::Data/Closed)
```

桌面端 IPC 命令清单：`list_hosts`、`add_host`、`update_host`、`remove_host`、`test_host`、`test_host_draft`、`policy_rules`、`exec_command`、`open_shell`、`write_session`、`resize_session`、`close_session`、`respond_prompt`、`import_ssh_config`、`list_known_hosts`、`remove_known_host`、`list_cloud_accounts`、`add_cloud_account`、`update_cloud_account`、`remove_cloud_account`、`test_cloud_account`、`test_cloud_account_draft`、`sync_cloud`、`list_cloud_instances`、`list_cloud_resources`、`get_cloud_cost`、`list_registry_sources`、`add_registry_source`、`update_registry_source`、`remove_registry_source`、`test_registry_source`、`test_registry_source_draft`、`sync_registry`、`list_registry_instances`、`list_registry_services`、`list_registry_configs`、`get_architecture_graph`、`get_architecture_runtime`、`list_notification_channels`、`add_notification_channel`、`remove_notification_channel`、`list_alert_rules`、`add_alert_rule`、`remove_alert_rule`、`send_test_alert`、`test_notification_channel`、`list_alerts`、`list_messages`、`save_message`、`set_message_read`、`mark_all_messages_read`、`mark_messages_by_key_read`、`delete_message`、`clear_read_messages`、`message_counts`。

M1 桌面端：多会话标签（每个标签一个常驻 `TerminalPane`，切换仅显示/隐藏并在激活时 `fit+focus`）；快速执行条复用 `exec_command` 策略门与确认弹窗；已知主机/策略规则入口固定在会话标签栏右侧；导入 `~/.ssh/config` 结果进入消息中心。

启动自动更新（v1.0.0）：Tauri 初始化 `tauri-plugin-process` 与 `tauri-plugin-updater`；前端 `shell/updater.ts` 在启动约 1.2 秒后调用 `check()`（跳过开发模式，15 秒超时，检测失败静默忽略），读取 `https://github.com/xienanbo/Mediterranean/releases/latest/download/latest.json`。发现新版本时通过消息中心（key=`app-update`，不可静默）展示下载进度，自动 `downloadAndInstall`（Windows `passive` 模式）后 `relaunch()`；只接受通过 `tauri.conf.json` 内置公钥验签的更新包。

### 3.6 云平台对接（M3）

- 端口：`ports::CloudProvider`（`provider()`、`list_instances(creds, regions)`、`get_costs(creds, period, region_hint)`）与 `ports::CloudStore`（账号/实例/费用持久化）。`CloudCredentials { access_key_id, secret_access_key }` 仅在应用层从 Vault 解密后传给 adapter。
- 应用层（`application/src/cloud.rs`）：`add_cloud_account`（校验 provider ∈ {aliyun,huawei,tencent}、名称唯一，secret 写入 `vault` 的 `cloud:<id>:secret`，账号表仅存 AK ID 与地域）；`remove_cloud_account`（删除账号并通过 SQLite 事务级联清理实例/费用 + 删 vault 密文）；`sync_cloud(account?, period?)`（按账号调用 provider.list_instances，回填 account_id/provider 后整体替换实例；period 提供时同时拉取费用并缓存，失败记入 `cost_error` 不中断实例同步）；`list_cloud_instances`（读取时与当前 hosts 动态计算关联）；`get_cloud_cost`（默认缓存命中，refresh 强制拉取）。
- 自动关联规则（`link_instance_to_host`，按优先级取首个）：`public_ip` 与 host.address 相等 → `private_ip` 相等 → host.name 等于实例名或实例 ID（`name`）。输出 `CloudInstanceWithLink` 展开实例字段并带 `linked_host_id/linked_host_name/link_reason`。
- 签名实现：
  - 阿里云：参数按 key 排序 → RFC3986 编码 → `GET&%2F&percentEncode(canonical)` → HMAC-SHA1(`secret + "&"`) → Base64。
  - 华为云：`SDK-HMAC-SHA256
{X-Sdk-Date}
hex(sha256(CanonicalRequest))`，签名头 `host;x-sdk-date`，HMAC-SHA256(secret)。
  - 腾讯云：TC3 规范请求（content-type;host）→ `TC3-HMAC-SHA256
{ts}
{date}/{service}/tc3_request
hex(sha256(CR))` → 日期派生密钥三级 HMAC-SHA256。
- 存储表：`cloud_accounts`、`cloud_instances`、`cloud_resources`（扩展资源：EVS/EIP/ELB/监听器/证书/HSS/RDS/DCS/RocketMQ/SMN/OBS/KMS/VPC/子网/安全组等，`resource_type/resource_id/data_json`）、`cloud_costs`。
- 桌面「云平台」视图（`CloudView.tsx` + `cloud/`）：已合并原主机资产页；左栏云账号（含「全部云账号」与弹窗编辑/测试），主区按资产类型标签切换 ECS 与各扩展资源表；ECS 行点击显示挂载 EVS/EIP/HSS 详情，资源行点击显示完整字段；保留费用卡片、账期查询与同步按钮，所有操作反馈进入全局消息中心。

### 3.7 注册中心与架构视图（M4）

- 端口：`ports::RegistryProvider`（`provider()`、`list_instances`、`list_configs` 等）与 `ports::RegistryStore`（源、服务实例、配置持久化）。
- 应用层（`application/src/registry.rs`）：`add_registry_source`（provider 限 nacos、名称唯一、URL 规范化：必须 http(s)，去尾 `/` 与尾部 `/nacos`；username 与 password 必须成对，password 存 vault `registry:<id>:password`）；`remove_registry_source`（事务删除源+实例+配置+密文）；`sync_registry`（自动遍历全部命名空间、分组、服务实例与配置，回填 registry_id 后替换并统计）；`list_registry_instances`（按 IP==host.address 动态关联主机）；`list_registry_services`（按 registry/namespace/group/service 聚合健康与总数）。
- Nacos adapter：v1 API — 可选登录 `POST {base}/nacos/v1/auth/login`（form username/password → accessToken，后续请求带 `accessToken` query）；`GET {base}/nacos/v1/ns/catalog/services`（分页）；对每个服务 `GET {base}/nacos/v1/ns/instance/list`（解析 v1/v2 hosts）；配置分页拉取 `configs` 内容（供架构图配置引用推导与配置管理页）。
- 架构图应用层（`application/src/architecture/`）：
  - `mod.rs`：`get_architecture_graph()` 读取云账号、云实例、扩展资源、主机、注册中心源、服务实例、配置，调用 `graph::build_topology_graph(...)` + `config_edges::attach_config_reference_edges(...)`，并写入注册中心配置数量等元数据；`get_architecture_runtime()` 在 `runtime.rs` 中实现；单元测试位于 `mod.rs` 的 `tests`。
  - `graph.rs`：纯拓扑构图（云资源节点、扩展资源关系 `attached_to/encrypted_by/uses_bandwidth/in_vpc/in_subnet/uses_security_group/protects/has_listener/uses_cert/node_of`、主机 `hosted_on`、注册中心 `registered_in/instance_of/runs_on` 等；云账号只作为节点 meta 筛选属性，不生成 `cloud_account` 节点）。
  - `config_edges.rs`：从 Nacos 配置内容提取主机/端点并按 Data ID 服务前缀关联服务，解析域名（异步 DNS，限 80 个、单次 800ms 超时）后匹配 RDS/DCS/RocketMQ/ELB 等端点，生成 `uses_middleware` 引用边。
  - `runtime.rs`：`get_architecture_runtime()` —— 云监控指标（当前华为云 Cloud Eye）+ 对具备凭据的主机调用 `runtime-snapshot` 模块采样；汇总指标与 TCP 连接流量为 `service_call` / `tool_traffic`，供架构图动画连线与 SSH 内部信息展示。
- 存储表：`registry_sources`、`registry_service_instances`、`registry_configs`（具体列见 `adapter-store`）；架构图/运行时结果不落库，实时计算。
- 桌面：`RegistryView.tsx`（连接管理弹窗 + 左右分栏服务/实例 + 配置管理）与 `ArchitectureView.tsx` + `architecture/` 模块（见 3.9）。

### 3.8 预警推送（M5）

- 端口：`ports::Notifier`（`kind()`、`send(url, secret, &NotificationMessage)`）与 `ports::AlertStore`（渠道、规则、历史、冷却状态持久化）。`NotificationMessage { event_type, severity, title, message, timestamp }`。
- 应用层（`application/src/alert.rs`）：
  - 渠道：`add_notification_channel`（kind ∈ {webhook, feishu}、名称唯一、URL http(s)、secret 可选写 vault `notify:<id>:secret`，`has_secret` 标记）；`remove_notification_channel` 同时删密文。
  - 规则：`add_alert_rule`（名称唯一、event_types 规范化去重、空=全部事件；channel_ids 支持名称或 id 解析为 id、空=全部渠道；cooldown_seconds 默认 300、上限 604800；enabled 默认 true）。
  - 触发：`trigger_alert(AlertEvent { event_type, severity, title, message, dedup_key })` 遍历启用规则，按 `event_matches_rule`（空或 `*` 或精确匹配，大小写不敏感）过滤；若规则 cooldown>0 且 `(rule_id, dedup_key)` 上次发送距今 < cooldown → `suppressed += 1` 跳过；否则按规则渠道（空=全部渠道）逐渠道投递（失败记录 `AlertDelivery.error` 不影响其他渠道），写入 `alerts` 与冷却时间，发布 `AlertRaised` 事件；返回 `AlertTriggerResult { event_type, matched_rules, suppressed, alerts }`。
  - 测试：`send_test_alert`（event_type=test、dedup_key=`manual_test`，走规则与冷却）；`test_notification_channel`（绕过规则/冷却直发单渠道并记录历史）。
  - 自动触发集成：`exec_command` 策略拒绝 → `policy_denied`；`test_connection` 失败 → `host_key_error`（critical）/ `host_connection_failed`；`sync_cloud_account` 与上次同步比较新增/移除实例 → `cloud_instances_changed`（首次建立基线不触发）；`sync_registry` 比较实例健康状态 → `registry_health_changed`（新增异常/恢复）。所有自动触发均为 best-effort（`let _ = trigger_alert(...)`，不掩盖原业务错误）。
- 适配器：Webhook 发送 JSON 原始串（签名必须对原始 body 计算）并可带 `X-Mediterranean-Signature: sha256=<hex>` 与 `X-Mediterranean-Event`；飞书发送文本消息，有 secret 时 `sign = base64(hmac_sha256(key="{ts}\n{secret}", msg=""))` 并附带 `timestamp` 字符串；响应 `code`/`StatusCode` 非 0 视为失败。
- 存储表：`notification_channels(id PK, name UNIQUE, kind, url, has_secret, created_at, updated_at)`；`alert_rules(id PK, name UNIQUE, event_types_json, channel_ids_json, cooldown_seconds, enabled, created_at, updated_at)`；`alerts(id PK, rule_id, rule_name, event_type, severity, title, message, dedup_key, deliveries_json, created_at)`；`alert_cooldowns(rule_id, dedup_key, last_sent_at, PK 复合)`。
- 桌面「预警」视图（`AlertsView.tsx`）：渠道管理/单渠道测试、规则管理（事件/渠道复选、冷却、启用）、历史列表（级别徽标、投递状态徽标）与测试发送。

### 3.9 桌面端前端模块结构与消息中心

前端（`desktop/src/`）按「页面容器 / 领域模块 / 共享基础库」分层，避免单文件功能堆砌：

| 模块 | 职责 |
|---|---|
| `App.tsx` | 应用外壳与工作台编排（导航、多会话终端、工作台侧栏、全局消息中心 Provider/Rail、本窗口确认弹窗、CLI/AI 待审批弹窗（监听后端 approval.poll 推送）） |
| `Sidebar.tsx` | 所有左侧实例栏共享原语：可拖动记忆宽度、`SidebarPanel`、`ContextMenu`、无遮罩可拖动 `Modal` |
| `MessageCenter.tsx`（门面） + `message-center/` | 独立消息中心模块：`types.ts`（消息契约）、`constants.ts`（等级样式/自动消失策略）、`icons.tsx`、`store.ts`（IPC 持久化桥接 + 浏览器预览内存兜底）、`context.tsx`（Provider/Context/气泡栈/会话静默/动作执行/分页状态）、`MessageCenterUI.tsx`（消息中心面板/消息卡/分页栏/左侧窄栏入口） |
| `ArchitectureView.tsx` + `architecture/` | 架构页容器与领域模块：`types.ts` 拓扑/运行时/注册配置类型；`constants.ts` 类型/连线/属性字典；`icons.tsx` 象形图标与品牌色；`ui.tsx` 状态点/徽标/迷你仪表/流量数字；`layout.ts` 纵向单页布局与容器/嵌入计算；`edgeRouting.ts` 正交通道连线路由；`NodeCard.tsx` 各类节点卡片（memo）；`DetailPanel.tsx` 悬浮节点详情（含 SSH 内部信息）；`Minimap.tsx` 可折叠半透明概览（独立滚动监听）；`ViewOverlays.tsx` 右上角图例/筛选与左下角缩放/全屏悬浮控件 |
| `CloudView.tsx` + `cloud/` | 云平台/主机资产合并页；`cloud/model.ts` 数据类型/格式化/字段提取，`cloud/CloudAccountForm.tsx` 账号弹窗表单 |
| `RegistryView.tsx` + `registry/` | 注册配置中心页；`registry/model.ts` 类型/key 计算，`registry/RegistrySourceForm.tsx` 连接弹窗表单 |
| `workspace/` | 工作台主机表单 `HostForms.tsx`（单台/批量）、`TerminalPane.tsx`（xterm 会话）、`types.ts`（Host 模型） |
| `shell/` | `WindowControls.tsx` 无边框窗口最小化/最大化/关闭控制；`updater.ts` 启动自动更新流程 |
| `lib/` | `format.ts` 共享格式化（时间/速率/容量/脱敏/解析），`ui.ts` 共享表单与按钮样式常量，`scheduler.ts` 调度触发与数据变更/任务状态事件订阅 |
| `AlertsView.tsx` / `ActivityView.tsx` / `ReleaseView.tsx` / `CodeBlock.tsx` | 预警中心、执行记录（CLI/AI/桌面端操作、策略拦截、审批记录，后端 activity.poll 任务驱动自动刷新）、发版与代码（Jenkins 任务/构建 + 本地仓库状态/日志/切换版本，监听后台 `git-sync-result` 刷新并报错）、代码块与终端输出高亮（`App.tsx` 保留为共享工作台状态的总编排，不再继续拆） |

**消息中心契约（所有页面统一遵守）**：
- 发送：页面使用 `useMessageNotifier()` 获取稳定 `notify(input: NotifyInput)`；避免订阅消息列表导致页面重渲染。
- `NotifyInput` 字段：`level`（`info | success | warning | error`）、`title`、`summary`（气泡概要，缺省截取自 content）、`content`（完整正文）、`page` + `pageId`（来源页面，可跳转；`pageId` 对应 `workspace/cloud/registry/architecture/alerts/activity`）、`key`（去重与静默键：同 key 原地更新并重新未读）、`actions?: MessageAction[]`（存在即交互消息，纯提示不传）、`muteable`、`autoDismissMs`、`toast`。
- 消费 UI：全局 Provider 渲染右上角气泡栈（纯提示按等级自动消失，错误常驻）；左侧窄栏图形入口带未读角标；消息中心面板支持全部/未读/交互筛选、已读未读切换、全部已读/清除已读、按页面跳转、操作执行、删除，以及分页栏（每页 10/20/50 条、上一页/下一页、总数/页数）。
- **持久化与分页（v1.0.0）**：消息写入 SQLite `messages` 表（`save_message` upsert，同 `id` 原地更新）；列表由后端分页查询（`list_messages` 同时返回全局计数，另有 `message_counts` 命令），筛选与全局计数（全部/未读/交互）均在 SQL 中完成；页面只持有当前页数据。消息的动作 `onClick` 回调不持久化——重启后历史交互消息保留动作标签为禁用态 `staleActions`（提示"应用重启后该交互动作已失效"），`interactive` 标记仍参与筛选。非 Tauri 环境（纯浏览器预览）由 `store.ts` 的内存实现兜底。
- 「本次使用不再提示」：按 `key` 写入 `sessionStorage`，本次运行静默后续同 key 消息并通过 `mark_messages_by_key_read` 将库内该 key 消息标为已读；重开应用恢复。
- 现状：工作台、云平台、注册配置中心、架构、预警、系统更新均通过该模块输出成功/警告/错误/交互消息；架构运行时采集提示/失败已从页面内联移除，进入消息中心并支持「重新采集」交互动作。

**架构视图性能与交互要点**：
- 单页纵向流向 + 自动适宽缩放；节点卡片 `React.memo`，选中切换只重渲染受影响卡片；概览图滚动状态内聚在 `Minimap` 内并用 rAF 节流，避免滚动触发整页重渲染。
- 节点详情为悬浮面板，不改变画布布局宽度；缩放/全屏与图例/筛选为半透明悬浮控件，悬停/操作恢复不透明；`Ctrl+滚轮`放大以鼠标焦点为中心、缩小保持居中。

### 3.10 Jenkins、本地 Git 与操作策略门（v1.2.0）

- **Jenkins**：`adapter-jenkins`（`HttpJenkins`）实现 `ports::JenkinsApi`（`test_connection` / `list_jobs` / `list_builds` / `get_build`），Basic 认证（用户名 + API Token，Token 存 vault `jenkins:<id>:token`，`verify_tls=false` 时 `danger_accept_invalid_certs`）。根 API 用 `tree` 一次取任务及 `lastBuild/lastSuccessfulBuild/lastFailedBuild` 摘要（文件夹任务递归展平）；构建详情解析 `lastBuiltRevision.SHA1`、参数、`changeSet`、触发人，`commit_sha` 回退顺序为 lastBuiltRevision → 提交类参数（如 `GIT_COMMIT`）→ changeSet 首条；都没有则报 `invalid_input`，不猜测。
- **任务解析**：`domain::split_job_name` 按已知环境后缀（`hw-prod/hw-test/prod/uat/test/dev`，最长优先）拆分 `<service>-<env>`；`App::sync_jenkins` 缓存任务摘要到 `jenkins_jobs`（`replace_jenkins_jobs` 按服务器整体替换）；`App::resolve_last_success(service, env)` 取 `lastSuccessfulBuild` 的真实构建详情得到 `commit_sha`。
- **本地 Git**：`adapter-git`（`SystemGit`）实现 `ports::GitOps`，调用系统 `git -C <path>`（`GIT_TERMINAL_PROMPT=0`、180s 超时）：`validate_repo`、`status`（branch/head/subject/detached/dirty/untracked/changes）、`fetch --prune`、`sync`（fetch 后仅当在分支上、工作区无已跟踪修改且有 upstream 时 `merge --ff-only @{u}`；detached/dirty/无 upstream 只 fetch 并在 `note` 说明）、`resolve_commit`、`switch_detach`（`checkout --detach <sha>`；dirty 且无 `discard` 返回错误，`discard` 先 `reset --hard HEAD`，未跟踪文件保留）、`log`。
- **切换版本**：`App::switch_git_repo` 先解析目标 commit（`--rev` 或 `--env` → Jenkins 最后成功 commit），生成规范操作文本 `git switch --repo <repo> --rev <完整SHA>[ --discard]`；`--dry-run` 只返回结果不切换不审批；否则经操作策略门 + 审批 broker 后才调用 `git_ops.switch_detach`，成功后活动记录 `git_switch`（失败 `git_switch_failed`）。`--env` 的审批绑定解析时的完整 SHA，上游发布变化后需重新获取审批。
- **操作策略门（`application/src/operation.rs`）**：`App::authorize_operation(operation, target, command, &OperationOptions)` 复用 `PolicyEngine` 与审批 broker，但使用独立的操作规则族（`domain::OperationRule { id, operation, description, pattern, effect }`；`builtin_operation_rules` + `policy.toml` `[[operation_rules]]`）。同一 deny-first/首个 require_confirm 语义；`AppError::ConfirmationRequired.target` 统一承载目标（主机名/repo 名），CLI 退出码 3 的 `details` 同时给 `target` 与兼容字段 `host`。内置规则：`git` — `confirm-git-discard`（`--discard`，优先）、`confirm-git-switch`（`git switch`）、`deny-git-force-remote`（force/mirror/delete push）；`jenkins` — `confirm-jenkins-trigger`（预留 trigger/rebuild/stop）、`deny-jenkins-delete`。`OperationOptions{approval_id, actor, human_approved}`：仅桌面端在用户点击确认后使用 `human_approved=true`（deny 仍生效），CLI/AI 调用从不置位。`git fetch` 为只读远端元数据，不经审批。
- **后台拉取**：桌面端 `scheduler_tasks.rs` 的 `git.fetch` 任务（启动 15 秒后首跑；GitLab/Jenkins 页前台 120 秒、后台/隐藏 300 秒）调用 `App::background_sync_git()` 或手动触发的 `fetch_git_repos`，结果通过 Tauri 事件 `git-sync-result` 与 `data://changed` 广播，`ReleaseView` 刷新状态并把失败写入消息中心（key=`git-sync-failed-<repos>`，可静默）。
- **桌面命令**：`list_jenkins_servers/add_jenkins_server/remove_jenkins_server/test_jenkins_server/sync_jenkins/list_jenkins_jobs/jenkins_job_builds/jenkins_last_success`、`list_git_repos/add_git_repo/remove_git_repo/fetch_git_repos/git_repo_log/switch_git_repo`；`ReleaseView.tsx` 提供 Jenkins 发布面板与本地代码仓库面板（状态、fetch、日志、切换版本预演+确认弹窗）。
- **CLI**：`jenkins server add|list|remove|test`、`jenkins sync|jobs|builds|last-success`、`git repo add|list|remove`、`git status|fetch|log|switch [--rev|--env] [--discard] [--dry-run] [--approval]`；`policy list` 同时输出 `operation_rules`；`context` 增加 `jenkins_servers`、`git_repos` 与计数；新增 guide 主题 `jenkins`、`git`（`AGENT_DOC_VERSION` 升至 2）。

### 3.11 统一后台调度与前后端数据边界

**职责边界**：Rust 后端是唯一数据源，负责远端/本地重 I/O、缓存、刷新时机、单飞、超时与失败退避；前端只做展示与交互（筛选、排序、表单草稿、选中状态、UI 类定时器），不再持有数据轮询定时器，只通过 `query` 读缓存、`trigger_task` 触发刷新、监听 `data://changed` 事件重载。用户明确动作（执行命令、测试连接、CRUD、审批响应、切换 Git 版本、查看构建详情等）仍走同步 `invoke` 请求-响应。

**调度引擎**（`crates/scheduler`，桌面进程内单实例运行）：
- 调度器单 tokio 循环按最近到期时间睡眠；每个任务带 `TaskSpec{schedule, gating, timeout, initial_delay, dependents, backoff}`。
- `Gating::Ui { pages, active, inactive, hidden, refresh_on_activate, min_gap }`：前端在页面切换、窗口 `focus/blur`、`visibilitychange` 时调用 `set_ui_context { page, focused, hidden }`；窗口聚焦且当前页命中 → `active` 周期；开着但没在看该页/失焦 → `inactive`（`None` 暂停）；最小化/隐藏 → `hidden`（`None` 暂停）；切到该页且距上次完成超过 `min_gap`（或从未运行）立即刷新。`Gating::Always` 不受 UI 影响。
- 默认单飞：同一任务运行中再次到期/手动触发时合并到当前运行，`trigger_task(wait=true)` 的多方调用共享同一次结果；超时返回错误并进入指数退避（5 秒起，2x，封顶 5 分钟，成功清零）；成功后可立即标记 `dependents` 任务到期。
- 任务状态通过 `scheduler_status` 命令返回，并在每次 `started`/`finished` 时通过 `scheduler://task-state` 广播。
- 事件载荷保持小体积：任务完成写缓存后发 `data://changed { domain, args }`，前端按 domain 重新查询缓存。

**任务清单**（`desktop/src-tauri/src/scheduler_tasks.rs`）：

| 任务 | 类型/触发 | 说明 |
|---|---|---|
| `approval.poll` | Always 1s | 待审批列表变化时发 `approval://refresh`；把未过期待审批同步为系统通知（摘要 + 允许执行/拒绝按钮，点击通知聚焦窗口并定位审批弹窗） |
| `activity.poll` | Ui `activity`，前台 5s，后台/隐藏暂停 | 执行记录变化时发 `data://changed("activity")` |
| `git.fetch` | Ui `gitlab`/`jenkins`，前台 120s / 后台与隐藏 300s，启动 15s 后首跑 | 定时 `background_sync_git`（fetch + 干净分支快进）；手动触发带 `{repo}` 参数走桌面端 actor，发 `git-sync-result` + `data://changed("git.fetch")` |
| `cloud.assets` | Ui `cloud`/`architecture`，前台 300s / 后台 1800s / 隐藏暂停 | 调 `sync_cloud` 刷新账号的全部实例/扩展资源/费用记录；支持 `{accountId, period}` 手动单账号同步；完成后发 `data://changed("cloud.assets")` |
| `cloud.finance` | Ui `cloud`，前台 300s / 后台 1800s / 隐藏暂停 | 刷新费用看板（余额/续费/近 30 天按需/近 12 月账单）并写 SQLite 缓存；账号间串行；完成后发 `data://changed("cloud.finance")` |
| `registry.sync` | Ui `registry`/`architecture`，前台 120s / 后台 600s / 隐藏暂停 | 调 `sync_registry`；发 `data://changed("registry")` |
| `jenkins.sync` | Ui `jenkins`，前台 120s / 后台 1800s / 隐藏暂停 | 调 `sync_jenkins`；发 `data://changed("jenkins")` |
| `gitlab.sync` | Ui `gitlab`，前台 300s / 后台 1800s / 隐藏暂停 | 同步/克隆 GitLab 项目，保留 `gitlab://sync-progress` 进度事件；发 `data://changed("gitlab")` |
| `architecture.runtime` | Ui `architecture`，前台 30s / 后台与隐藏暂停 | 调 `App::get_architecture_runtime`（主机 SSH 有界并发采样 + 云监控 + 缓存快照）；发 `data://changed("architecture.runtime")` |

- 架构运行时缓存：`App.architecture_runtime_cache` 保存最近一次 `ArchitectureRuntime`；桌面 `get_architecture_runtime` 默认返回缓存（缓存为空时才现采），`ArchitectureView` 首次进入读缓存或现采一次，之后通过 `architecture.runtime` 任务每 30 秒刷新并监听事件重载；`cloud.assets`/`registry` 事件触发架构图重载。
- 前端统一入口：`desktop/src/lib/scheduler.ts` 提供 `triggerTask`、`onDataChanged`、`onTaskState`、`schedulerStatus`；各页面已移除数据轮询 `setInterval`，手动“同步/刷新/重新采集”按钮统一触发对应任务并等待结果。
- 边界：调度器运行在桌面端进程内（单实例）；桌面未运行时不执行定时任务；CLI/AI 审批仍通过 `approval.poll` 触发系统通知与桌面弹窗。

## 4. 数据与安全

### 4.1 数据目录

默认由 `directories::ProjectDirs::from("dev", "Mediterranean", "Mediterranean")` 决定（Windows 为 `%APPDATA%\Mediterranean\Mediterranean\data`，由 `ProjectDirs::from("dev","Mediterranean","Mediterranean").data_dir()` 决定），`--data-dir` 可覆盖。

- `mediterranean.db`（SQLite WAL）：
  - `hosts(id PK, name UNIQUE, address, port, username, auth_json, tags_json, created_at, updated_at)`；`auth_json` 仅存 `AuthMethod` 引用（`host:<id>:password` / `host:<id>:passphrase`），不存明文。
  - `known_hosts(host, port, fingerprint, updated_at, PK(host,port))`。
- `messages(id PK, dedup_key, level, title, summary, content, page, page_id, created_at(Unix ms), is_read, muteable, interactive, actions_json)`：消息中心历史；索引 `idx_messages_created(created_at DESC, id DESC)`、`idx_messages_key(dedup_key)`；按 `created_at DESC, rowid DESC` 倒序分页。
- `approvals(id PK, kind, target, command, rule_id, reason, status, created_at, expires_at, decided_at, decided_via, consumed_at)`：非交互调用的人工审批请求（Unix ms）；索引 `idx_approvals_status(status, created_at DESC)`；`status ∈ pending|approved|denied|consumed`。
- `activity(id AUTOINCREMENT PK, ts, actor, kind, target, command, ok, exit_code, summary)`：CLI/桌面端执行与策略/确认活动记录（Unix ms）；索引 `idx_activity_ts(ts DESC, id DESC)`；v1.2.0 起还记录 `git_fetch`/`git_fetch_failed`/`git_switch`/`git_switch_failed` 与非 SSH 操作的 `policy_denied`/`confirmation_*`。
- `jenkins_servers(id PK, name UNIQUE, url, username, verify_tls, created_at)` + `jenkins_jobs(id PK, server_id, name, full_name, url, color, service, environment, last_build_number, last_build_result, last_success_number, last_success_time, last_success_duration_ms, last_failure_number, last_failure_time, last_duration_ms, synced_at, UNIQUE(server_id, name))`，索引 `(server_id, service, environment)`；Token 在 vault（`jenkins:<id>:token`），不入库。
- `git_repos(id PK, name UNIQUE, path, service, remote, created_at, last_fetch_at, last_fetch_ok, last_fetch_error)`；只登记路径，不存储/修改远端凭据（由系统 git 管理）。
- `vault.bin`：`24B nonce || XChaCha20-Poly1305(JSON map<string,string>)`；写入临时文件（带 pid）后原子替换；每次读写先获取跨进程独占锁 `vault.lock` 并从磁盘重载。
- `policy.toml`：自定义规则（首次启动写入模板）。
- 主密钥：`keyring` 服务名 `Mediterranean` / 用户名 `vault-master-key`；无钥匙串时降级 `master.key`。
- AI 注入物（`agent setup` 生成）：用户级 `~/.mediterranean/agent/{state.json,memory.md}`，以及各目标自己的文件（Claude：`~/.claude/skills/mediterranean-ops/SKILL.md` + `~/.claude/CLAUDE.md` 内带标记规则块；Cursor：`.cursor/rules/mediterranean-ops.mdc`；Codex：`~/.codex/AGENTS.md`；Generic：`.mediterranean/agent/mediterranean-ops.md`）。

### 4.2 CLI 自描述（manifest）与 AI 接入面

`mediterranean manifest` 直接遍历 clap `Command` 树生成 JSON：
- 顶层：`schema_version`、`name`、`version`、`agent_doc_version`、`description`、`usage`、`conventions`（数据目录、审批流程、发现入口、原生执行语义）、`exit_codes`、`risk_levels`、`guides[{topic,summary}]`、`commands`。
- 每个节点：`path`、`summary`、`risk`（low/medium/high）、`args[{...,sensitive}]`（参数名含 password/passphrase/secret/token 时标 `sensitive: true`）、`subcommands`、`side_effect`、`idempotent`、`confirmation_mode`（`none|policy_gate|human_only`）、`requires_human_confirmation`；主要命令附 `examples`、`data_schema`、`notes`。`exec` 标记 `requires_policy_gate` 与 `requires_host_key_trust`。
- 保证「实际命令 = 自描述」不漂移。
- `mediterranean guide [topic]`：10 个内置主题（overview/exec/hosts/cloud/registry/alerts/approvals/agent/jenkins/git），由 `include_str!` 内置在二进制中，与版本一致；纯文本输出。
- `mediterranean context`：纯文本实时状态摘要（版本、数据目录、主机（不含凭据）、Jenkins 服务器名称/URL、登记的 Git 仓库、各类资源数量、策略规则/操作规则数量、待审批请求、agent 状态）；事实不放进注入的记忆，避免过期。
- 操作规则：`policy list` 的 `operation_rules` 暴露 `git`/`jenkins` 规则族；`git switch` 节点标记 `requires_policy_gate` 与 `operation_policy: "git"`。
- `mediterranean agent ...`：`install`（自安装：把当前 exe 复制到 `%LOCALAPPDATA%\Mediterranean\bin`，同版本同内容跳过、已安装更新版本则保留；写入 HKCU `Environment\Path` 并广播环境变更；默认仅在未安装/`stale`/`cli_changed` 时刷新注入物）、`setup`（按 target/scope 幂等写入技能、带标记规则块、记忆指针与 `state.json`，`--dry-run` 只预览）、`check`（返回 `installed/stale/cli_changed/missing_files/command`，`stale` 仅在模板版本变化或文件缺失时为真）、`print --kind`、`bootstrap`。
- GUI 集成 CLI：NSIS 安装阶段的 `NSIS_HOOK_POSTINSTALL` 与桌面端每次启动（`desktop/src-tauri/src/cli_integration.rs`）都会用内置 sidecar 执行 `mediterranean agent install --scope user`；安装 GUI 必然安装并配置 CLI，无选择项。桌面自动更新/手动重装后同样自动同步；若本机已单独安装更新的 CLI 则保留并用该 CLI 刷新配置。
- 引导页 `agent/bootstrap.md`（仓库根 `agent/`，同时内置到 `mediterranean agent bootstrap`）：说明 GUI 安装包已自动提供 CLI；仅单独安装 CLI 时通过 `agent/install.ps1` 一键安装（含 PATH）→ 运行 agent setup → 校验（含 `on_path`），不写死版本号，靠 release 稳定别名（`mediterranean-cli-x64-windows.zip`、`Mediterranean_x64-setup.exe`）与 GitHub latest API 解析最新版本。
- 一键安装脚本 `agent/install.ps1`（Windows PowerShell）：解析最新 release → 下载并校验 `SHA256SUMS.txt` → 解压到 `%LOCALAPPDATA%\Mediterranean\bin` → 写入用户级 PATH → 自动执行 `agent setup`（`--target` 默认按已有 `~/.claude`/`~/.cursor`/`~/.codex` 自动检测）与 `agent check`。
- 注入量原则：**规则全文且短，必须前置**（安全边界在第一次调用前就生效）；**技能只描述 Mediterranean 特有约定**（主机目标、批量格式、审批、失败兜底），Linux 命令与输出保持原生；**记忆只放指针**。`agent setup/install` 未显式指定 target 时通过 `Target::detect_all` 注入所有已存在的客户端（`.claude`/`.cursor`/`.codex`，都不存在时 `generic`），`--target` 支持逗号列表与 `all`；`check` 在出现新的 AI 客户端时判定 `stale` 并返回包含全部目标的 `command`；`on_path_hint` 区分“注册表 PATH 已有但当前进程未刷新”与“PATH 未配置”。模板变动提升 `AGENT_DOC_VERSION`（当前为 6，`crates/cli/src/agent.rs`），`agent check` 据此判断 `stale`。

## 5. 技术选型（M0 实装）

| 领域 | 选型 | 原因 | 备选（名词） |
|---|---|---|---|
| 语言 | Rust edition 2024 | 跨平台、单二进制、桌面/CLI 共享核心 | Go、C++、Zig |
| 异步运行时 | Tokio | 生态标准，russh/reqwest/Tauri 均依赖 | async-std、smol |
| 桌面壳 | Tauri 2 | 包体小、Rust 后端直连核心库、原生 IPC/事件 | Electron、Wails、egui、Slint、iced、Dioxus |
| 前端 | React + TypeScript + Vite + pnpm | 生态成熟度与组件供给 | Vue 3、Svelte、SolidJS、webpack、Rspack |
| 样式 | Tailwind CSS（+ 未来 shadcn/ui） | 无运行时开销、可定制 | Ant Design、MUI、Naive UI |
| 终端渲染 | xterm.js + fit/web-links 插件 | 事实标准 | hterm |
| SSH | russh 0.66（ring 后端）+ `channel.split()` | 纯 Rust 异步、PTY/SFTP、免原生依赖 | ssh2、openssh crate、libssh2 |
| 存储 | SQLite + sqlx 0.8（runtime-tokio, sqlite） | 与 Tokio 同运行时、迁移方便 | rusqlite、redb、sled、Diesel、SeaORM |
| 加密 | XChaCha20-Poly1305 + keyring 3 | 24B nonce 抗误用；系统钥匙串托管主密钥 | AES-256-GCM、age、sodiumoxide |
| CLI | clap 4 derive | 成熟、可直接反射生成 manifest | bpaf、argh、lexopt |
| 策略 | regex + globset（待接入）+ TOML 规则 | 声明式、可审计、无脚本运行成本 | Rhai、Cedar、Casbin |
| 事件总线 | tokio::sync::broadcast | 零额外依赖满足进程内联动 | flume、crossbeam-channel |
| 测试 | cargo test + Python paramiko 冒烟测试 + 策略暴力测试 | 真实 SSH 协议端到端覆盖与策略回归 | mockito、proptest |
| 自动更新 | tauri-plugin-updater + tauri-plugin-process | 官方插件；GitHub Release 静态 `latest.json` + 签名校验；Windows passive 安装 | Sparkle、Squirrel |
| 安装包 | NSIS（Tauri 内置，SimpChinese，自定义模板） | 中文向导、默认安装目录可按规则指定；与 updater 无缝配合 | WiX/MSI、Inno Setup |
| 发布 | GitHub Releases + tauri-action（手动触发工作流） | 公开仓库免服务器，安装包/签名/更新清单一体托管 | 对象存储静态托管、自建更新服务器 |

## 6. 代码约定

### 6.1 分层与依赖（硬约束）

- `domain` 只含纯数据模型与枚举（无 I/O、无异步）；`ports` 只含 trait 契约与少量跨层数据结构；`application` 只依赖 `domain`/`ports`，严禁依赖任何 adapter 或具体 IO；adapter 具体实现只在 `bootstrap` 装配；壳层（`cli`、`desktop`）只通过 `bootstrap::build_app` 获得的 `Arc<App>` 调用用例。
- 新增能力的标准路径：`domain` 模型 → `ports` trait/数据结构 → `application` 用例 → `adapter-*` 实现 → `bootstrap` 装配 → `cli`/`desktop/src-tauri` IPC。不得在壳层直接拼 SQL、读凭据库或调用云 API。
- 消息中心是「桌面壳能力」但仍遵守分层：`domain::message` + `ports::MessageStore` + `application/src/message.rs` + `adapter_store` 实现 + desktop IPC。

### 6.2 Rust 约定

- 错误：adapter 返回 `PortError`，application 返回 `AppError`（`From<PortError>` 统一转换），Tauri 命令对外 `Result<T, String>`；生产路径禁止 `unwrap()`/`expect()`（仅 `main`/测试允许）。best-effort 的副作用（预警触发、旧密文清理）显式忽略错误且不得掩盖主业务错误。
- 命名与序列化：Rust 标识符 snake_case；数据库列/JSON 字段 snake_case；Tauri 前端参数用 camelCase（Tauri 自动映射到 Rust snake_case）；内部枚举（如 `MessageLevel`/`MessageFilter`）serde `snake_case` 字符串存储。
- SQLite：表名蛇形复数（`messages`、`alert_rules`）；建表统一 `CREATE TABLE IF NOT EXISTS`，加列用 `PRAGMA table_info` 检查后 `ALTER TABLE`（见 `hosts` 迁移）；时间在既有表存 RFC3339 文本、消息表存 Unix 毫秒；连接开 WAL + busy_timeout。
- 注释与文案：公共类型/用例写 `///` doc 注释；面向用户的 UI 与 CLI 提示用中文，内部日志/错误可用英文；不写"解释代码怎么工作"的冗余注释，只解释约束与原因。
- 测试：单元测试放在对应实现文件末尾 `#[cfg(test)] mod tests`，不依赖真实外部服务（mock/固定向量/本地临时 SQLite）；新增用例覆盖正常路径与边界（如分页 clamp、筛选计数、审批单次消费与绑定、vault 跨实例并发、agent setup 幂等与 check 过期判定）。修改策略规则或命令视图必须跑 `python3 test/policy_bruteforce.py`；改动核心流程跑 `python3 test/smoke_cli.py`（覆盖新增审批流、截断/超时、stdin 密钥、agent 产物与 manifest 语义）；提交前至少 `cargo test --workspace` + `cd desktop && npx tsc --noEmit`。
- AI 注入模板：`crates/cli/templates/agent/{skill,rules,memory}.md`、`crates/cli/templates/guide/*.md`、仓库根 `agent/bootstrap.md` 均由 `include_str!` 编入二进制；修改模板后需提升 `AGENT_DOC_VERSION`（`crates/cli/src/agent.rs`）并同步各 target 生成逻辑与测试。

### 6.3 前端约定

- 目录职责：`XxxView.tsx` 是页面容器，只做数据加载、状态编排与组合；业务组件/模型/工具放对应模块子目录（`architecture/`、`cloud/`、`registry/`、`workspace/`、`message-center/`、`shell/`）；跨页面共享的格式化与样式常量放 `lib/`。页面模块之间不互相 import 私有组件，通过 `lib/` 或模块公开入口复用。
- 消息输出：所有页面统一用 `useMessageNotifier()` 的 `notify(input: NotifyInput)`，禁止自建 toast/alert；需要原地更新或"本次使用不再提示"的消息必须提供 `key`；交互消息动作出错由消息中心统一回报；用户可静默的消息默认 `muteable`。
- 样式与类型：Tailwind 原子类 + `lib/ui.ts` 共享表单/按钮类；TypeScript strict，`noUnusedLocals/Parameters` 开启，`npx tsc --noEmit` 必须 0 错；不使用 `any`。
- 版本号：UI 中的版本号来自 Vite 注入的 `__APP_VERSION__`（源自 `desktop/package.json`），不硬编码。
- 性能：长列表/画布组件用 `React.memo`，滚动/缩放类状态内聚并用 rAF 节流；消息中心列表分页在 SQL 侧完成，不在前端全量加载。
- 持久化：只能通过 IPC 命令访问 SQLite（`message-center/store.ts` 封装）；非 Tauri 环境保留内存兜底仅用于浏览器预览。

**前端工程化（v1.4.0 重构）**：
- IPC 收口：所有 Tauri 命令集中在 `desktop/src/api/`（`cloud.ts`/`registry.ts`/`hosts.ts`/`release.ts`/`alerts.ts`/`approvals.ts`/`architecture.ts`/`terminal.ts`/`errors.ts`），组件不直接 `invoke`；共享 DTO 统一定义在 `api/types.ts`（云平台/注册中心类型仍由各自 `model.ts` 提供唯一来源），`resources.ts`、`workspace/types.ts` 仅做再导出。
- 数据刷新：通用 `hooks/useDataChanged.ts`（订阅后端 `data://changed` 与本地 `lib/resourceEvents.ts` 的资源变更）与 `hooks/useAsyncData.ts`（缓存读取 + loading/error + 事件重载）；资源增删改不再通过 `key={viewRevision}` 强制重挂载整页，而是通知各视图原地重载，保留页面局部状态（架构页缩放/筛选、选中项等）。
- 模块拆分：`App.tsx` 的审批队列、UI 上下文上报、GitLab 进度、会话（`workspace/useSessions.ts`）、主机多选/拖拽（`workspace/useHostSelection.ts`）、资源操作（`workspace/useResourceActions.ts`）与弹窗（`workspace/ApprovalModal.tsx`/`PromptModal.tsx`/`GitLabProgressToast.tsx`）已抽为 hook/组件；`ReleaseView` 拆为 `release/JenkinsPanel.tsx` + `release/GitRepoPanel.tsx`；`ResourceSidebar` 拆为 `sidebar/{HostTree,CloudTree,RegistryTree,GitLabTree,JenkinsTree,TreeRow}.tsx`；`CloudFinancePanel` 拆为 `cloud/finance/{SpikeAlertCard,RenewalBalanceCards,BudgetCards,RankingCard,shared}.tsx`；`ArchitectureView` 数据加载抽到 `architecture/useArchitectureData.ts`；`AddCenter` 表单移到 `jenkins/JenkinsServerForm.tsx`、`gitlab/GitRepoForm.tsx`、`alerts/{ChannelForm,AlertRuleForm}.tsx`。
- UI 原语与确认框：`ui/Card.tsx`（`cardCls`/`cardShellCls`/`Card`）、`ui/Badge.tsx`、`ui/PageLoading.tsx`、`ui/ConfirmProvider.tsx`（`useConfirm` 统一替代 `window.confirm`，使用应用 Modal 风格）。
- 质量与构建：`pnpm lint`（ESLint 9 flat config + typescript-eslint + react-hooks 规则）、`pnpm format`（Prettier）、`pnpm test`（Vitest 覆盖 `architecture/layout|edgeRouting`、`cloud/model`、`registry/model`、`lib/format`、`lib/scheduler`）；视图/终端/弹窗/工具箱按 `React.lazy + Suspense` 懒加载，Vite `manualChunks` 拆分 `react` / `xterm` / `tauri` 独立 chunk（首屏入口 chunk 由约 775 KB 降至约 115 KB）。
- 数据刷新：前端不得为数据刷新写 `setInterval`/`setTimeout` 轮询；查询命令只读后端缓存，手动刷新调用 `triggerTask(taskId, args, true)`，数据更新通过 `onDataChanged(domains, reload)` 监听 `data://changed` 后重新查询；页面切换/焦点/可见性由 `App.tsx` 统一上报 `set_ui_context`，后端调度器负责决定刷新频率。

### 6.4 Git 与协作

- 提交信息采用 Conventional Commits 前缀：`feat:`、`fix:`、`refactor:`、`docs:`、`chore:`、`release:`，后接简短中文/英文说明；一个提交只做一件事。
- 禁止提交密钥与数据：`~/.tauri/mediterranean.key`、`vault.bin`、`*.db`、`.env*`、`target/`、`dist/`、`bin/*.exe` 已在 `.gitignore` 或约定不入库；GitHub Actions 签名密钥只放 Secrets。
- 文档与代码同步更新：用户可见变化改 `README.md`；方向/定位变化改 `docs/product.md`；架构/约定/接口变化改 `docs/architecture.md`。
- 发版前检查清单：版本号三处一致（`Cargo.toml` workspace、`desktop/package.json`、`desktop/src-tauri/tauri.conf.json`）→ `cargo test --workspace` → 前端 `tsc + build` → 冒烟与策略测试 → 重新生成 `manifest/mediterranean.manifest.json` → 打安装包并发布。

## 7. 构建、发布与自动更新

### 7.1 版本号规则

- `vMAJOR.MINOR.PATCH`：**MAJOR = 大更新**，**MINOR = 一般更新**，**PATCH = 小优化**；首个正式版 `v1.0.0`。
- 版本号唯一来源需同步三处：根 `Cargo.toml` 的 `[workspace.package].version`、`desktop/package.json`、`desktop/src-tauri/tauri.conf.json`（`Cargo.lock` 随构建自动更新；前端版本显示由 Vite 从 package.json 注入）。
- 发布 tag 固定为 `v<version>`（如 `v1.0.0`）。

### 7.2 本地构建与发布

```bash
# 1) 构建 CLI sidecar + NSIS 安装包 + 更新签名（需 updater 私钥）
python3 test/build_installer.py
#   等价于：python3 test/prepare_sidecar.py && cd desktop && pnpm tauri build

# 2) 生成 latest.json、独立 CLI 包与 SHA256SUMS，创建/更新 GitHub Release
python3 test/publish_release.py --notes-file release-notes/v1.1.0.md
#   支持 --skip-build 复用已构建产物、--draft 先建草稿
```

- 更新签名密钥：`pnpm tauri signer generate -w ~/.tauri/mediterranean.key` 生成（私钥绝不入库，**丢失后无法再为已安装用户推送更新，务必备份**；公钥写入 `tauri.conf.json` `plugins.updater.pubkey`）。本地构建时通过环境变量 `TAURI_SIGNING_PRIVATE_KEY`（路径或内容）提供给 Tauri。
- 产物位置：`target/release/bundle/nsis/Mediterranean_<version>_x64-setup.exe` 及其 `.sig`，`latest.json` 由 `publish_release.py` 生成在同一目录；独立 exe 复制到 `bin/Mediterranean-<version>.exe`（仅本地部署用，不入库）；独立 CLI 包由 `test/package_cli.py` 生成到 `dist/mediterranean-cli-<version>-x64-windows.zip`、稳定别名 `dist/mediterranean-cli-x64-windows.zip`、安装包稳定别名 `dist/Mediterranean_x64-setup.exe` 与 `dist/SHA256SUMS.txt`（包含 CLI zip、安装包别名哈希），供 AI 一键脚本与 README 直接下载链接使用。
- GitHub Actions：`.github/workflows/release.yml`（`workflow_dispatch` 手动触发）在 `windows-latest` 上执行 sidecar 构建 + `tauri-action@v1`（自动创建 Release 并生成 `latest.json`）→ `package_cli.py --include-setup` → `gh release upload` 上传独立 CLI 包、安装包稳定别名与校验和。需在仓库 Secrets 配置 `TAURI_SIGNING_PRIVATE_KEY`（私钥内容）与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`（可为空）。

### 7.3 安装包（NSIS）

- 配置：`bundle.windows.nsis` → `languages: ["SimpChinese"]`（中文安装向导）、`installMode: "perMachine"`、`template: "nsis/installer.nsi"`。
- 自定义模板 `desktop/src-tauri/nsis/installer.nsi` 基于 Tauri CLI 2.13.1 官方 `installer.nsi`，修改两处：`.onInit` 默认安装目录逻辑（存在 D 盘时默认 `D:\Program Files\Mediterranean`，否则回退 `$PROGRAMFILES64\Mediterranean`；用户仍可在目录选择页修改；升级/覆盖安装沿用上次安装目录 `RestorePreviousInstallLocation`），以及 `NSIS_HOOK_POSTINSTALL`——静默调用内置 sidecar `$INSTDIR\mediterranean.exe agent install --scope user` 安装并配置 CLI（不等待失败阻断安装，失败时桌面端启动会重试）。升级 Tauri CLI 大版本时需按新版本官方模板重新合并这些改动。
- CLI 集成：sidecar 由 `test/prepare_sidecar.py` 构建并作为 `externalBin` 打进安装包（落地为 `$INSTDIR\mediterranean.exe`）；`mediterranean agent install` 负责复制到 `%LOCALAPPDATA%\Mediterranean\bin\mediterranean.exe`、写入用户级 PATH（保留原注册表值类型并广播 `WM_SETTINGCHANGE`）、按需刷新 agent 注入物。桌面端 `cli_integration::ensure_cli_installed()` 每次启动执行同一命令以覆盖自动更新/重装/管理员上下文差异。

### 7.4 自动更新清单（latest.json）

`plugins.updater.endpoints` 指向 `https://github.com/xienanbo/Mediterranean/releases/latest/download/latest.json`；`bundle.createUpdaterArtifacts: true` 让 Tauri 产出安装包签名 `.sig`。清单结构：

```json
{
  "version": "1.0.0",
  "notes": "更新说明",
  "pub_date": "2026-12-22T10:00:00Z",
  "platforms": {
    "windows-x86_64": {
      "signature": "<安装包 .sig 文件内容>",
      "url": "https://github.com/xienanbo/Mediterranean/releases/download/v1.0.0/Mediterranean_1.0.0_x64-setup.exe"
    }
  }
}
```

客户端行为：启动后调用 `check()` → 有更新则消息中心展示进度并自动 `downloadAndInstall`（Windows `passive`：小进度窗口、无需交互）→ 安装完成后 `relaunch()`；下载/安装失败仅记录控制台日志，不阻塞使用；检测请求失败（离线等）静默跳过。

## 8. 扩展点（后续里程碑）

- **RegistryProvider**：已实现 Nacos v1 OpenAPI（自动遍历命名空间/分组、服务/实例/配置 + 主机/服务关联）；trait 预留 Consul/Eureka/K8s。
- **Notifier**：通用 webhook + 飞书机器人（签名校验），规则匹配与冷却去重；后续可增加静默时段/重试/升级。
- **TrafficSource**：当前架构流量来源为 SSH 主机 `runtime-snapshot` 的 established TCP 套接字采样（`ss -Htinp` + `/proc` 计数差分），后续可接 VPC Flow Log 或云厂商监控。

## 9. 状态与已知限制（v1.4.0）

- **CLI 原生模式与批量执行（待发布）**：
  - 默认 `exec` 改为原生/ssh 语义：位置参数 `exec <TARGET> '<linux 命令>'`（保留 `--host/--cmd` 兼容），单机 stdout/stderr 原样透传、进程退出码等于远程退出码；本地连接/主机不存在/主机密钥/超时为 255、审批 3、策略拒绝 4、参数错误 2；去掉 `[remote exit code: N]` 提示行。
  - 批量目标支持逗号列表、主机名通配符、`all`；输出以 `==> host <==` / `==> host (stderr) <==` 分块；策略预检全覆盖后以 `DEFAULT_BATCH_PARALLEL=8` 有界并发执行，结果按输入顺序输出；批量审批一次绑定精确解析的主机集合 + 命令原文 + 规则集合（`AppError::PolicyDeniedOnHost`、`ConfirmationRequired.hosts`）。
  - 新增 `mediterranean hosts`：每行一个主机名；CLI `exec`/批量/模块不再支持 JSON 输入输出（CLI 只输出原生文本；`manifest` 自描述除外）。
  - 技能/规则/记忆模板（`AGENT_DOC_VERSION=6`）瘦身并改为原生优先：CLI 不再支持 `--json`、不要求每次先取 `context`，只描述 `exec`/批量/审批（含 `--wait-approval` 同步/异步选择）/`hosts` 兜底/PATH 兜底；`agent setup` 自动检测并注入所有已存在的 AI 客户端（Claude/Cursor/Codex），`--target` 支持逗号列表/all；`agent check` 增加 `on_path_hint`。
  - 删除 `module` 子系统（CLI 命令、application 模块、桌面工具箱及对应 IPC）与 JSON 输出/输入路径；cloud/registry/jenkins/git/alert/policy/vault/known-hosts 等保留纯文本输出。限制：批量执行失败时按“任一台连接类错误优先 255，否则首个本地错误或首个远程非 0”聚合退出码；批量审批有效期内主机集合变化会使审批失效；AI 技能/规则需安装新 CLI 后执行 `agent install`/`agent setup` 刷新到文档版本 5。
- **桌面端集成 CLI（v1.3.0）**：
  - 新增 `mediterranean agent install`：自安装到 `%LOCALAPPDATA%\Mediterranean\bin`（同版本同内容跳过；已安装更新版本则保留），写 HKCU `Environment\Path` 并广播环境变更，按需执行 agent setup；结果字段 `binary_action/path_updated/path_present/setup_action/setup`；manifest/guide 已更新。
  - NSIS `NSIS_HOOK_POSTINSTALL` 与桌面端启动共同调用该命令；桌面端启动失败仅记录日志不阻塞启动；安装器阶段以管理员提权上下文执行，若安装时使用了不同的管理员账户，实际用户首次启动桌面端会再次同步到该用户目录。
  - 卸载桌面端目前不会移除独立 CLI、用户 PATH 条目或 AI 注入物（CLI 支持单独安装，卸载视为保留独立工具）；仅 GUI 安装包会打包 sidecar，单独安装 CLI 不受影响。
  - `package_cli.py --include-setup` 额外生成安装包稳定别名 `dist/Mediterranean_x64-setup.exe`，README 直接链接到稳定下载别名。
- **Jenkins 与本地 Git（v1.2.0）**：
  - 新增 `adapter-jenkins`、`adapter-git` 两个 adapter crate 与 `JenkinsApi/JenkinsStore`、`GitOps/GitRepoStore` 端口；`application::{jenkins,git,operation}` 用例；`jenkins_servers/jenkins_jobs/git_repos` 表；`ReleaseView` 桌面页面；CLI `jenkins`/`git` 命令、`guide jenkins/git`、manifest 语义与示例；`AGENT_DOC_VERSION=2`。
  - 操作策略门：`PolicyEngine` 增加 `evaluate_operation`/`operation_rules`（与主机命令规则分族，`policy.toml` 支持 `[[operation_rules]]`）；`git switch`/`--discard` 走共享审批 broker（kind=`git`、target=仓库名、command=规范文本含完整 SHA、一次性）；桌面端操作在 UI 预演+确认后以 `human_approved` 执行（deny 仍生效）。
  - 后台任务：桌面端每 5 分钟对所有登记仓库 fetch（干净分支且配置 upstream 时 `merge --ff-only`；detached/dirty 只 fetch），失败进消息中心。
  - 任务与环境解析目前按 `<service>-<env>` 后缀约定（`hw-prod/hw-test/prod/uat/test/dev`），其他命名规则的任务 `environment` 为空，需按约定改名或后续增加显式映射配置；Jenkins 仅支持用户名 + API Token Basic 认证与 JSON API，仅实现查询与“最后成功构建→commit”，尚未实现触发构建/回滚；构建未记录 git 信息时无法解析提交（明确报错）；git 仅支持已存在的本地仓库（不负责 clone），切换固定为 detached HEAD；`--discard` 仅丢弃已跟踪修改、保留未跟踪文件；后台拉取仅在桌面程序运行期间生效；`resolve_last_success` 依赖已同步的任务缓存（先 `jenkins sync`）。
- **AI 开箱即用与审批（v1.1.0）**：
  - 新增 `agent bootstrap.md`（仓库 `agent/`）+ `mediterranean agent setup/check/print/bootstrap`：按 target（claude/cursor/codex/generic）与 scope（user/project）生成技能、带标记幂等规则块、记忆指针与 `state.json`；`agent check` 用 `agent_doc_version` 判断注入物是否过期，CLI 小版本升级不会误报。
  - 新增 `guide [topic]`（9 个内置主题）、`context`（实时状态摘要）、manifest 语义增强（`side_effect/idempotent/confirmation_mode/examples/data_schema/notes`、参数 `sensitive`、`guides`、`agent_doc_version`）、错误信封扩展（`hint/retryable/details`）。
  - 新增人工审批 broker：`approvals` 表 + CLI 退出码 3 返回 `details.approval_id` + 桌面端待审批弹窗（2 秒轮询）+ 交互终端 `approval approve/deny`（非 TTY 返回 `human_channel_required`）+ `--approval <id>` 一次性、绑定主机/命令/规则；`exec --dry-run`、`--timeout`。
  - 新增 `activity` 表与桌面「执行记录」视图、`mediterranean activity list`：记录 CLI/桌面端 exec、策略拒绝、确认请求/拒绝、审批无效等（best-effort）。
  - 凭据录入支持 stdin：`--password-stdin`、`--passphrase-stdin`、`--secret-access-key-stdin`、`--secret-stdin`、`--value-stdin`（兼容原有明文参数但 manifest 标注 `sensitive`）。
  - 发布新增独立 CLI 包 `mediterranean-cli-<version>-x64-windows.zip` 与 `SHA256SUMS.txt`。
  - vault 每次操作加跨进程独占文件锁 `vault.lock` 并从磁盘重载，修复桌面端与 CLI 并发写入丢更新。
  - 限制：审批/策略门为防误操作与人工确认机制，不是同用户恶意进程的密码学隔离；CLI 创建审批后会尝试唤起/聚焦桌面端审批弹窗，若桌面端未安装或启动失败仍可用交互终端 `approval approve`；主机密钥信任仍走交互式 `host test`/桌面端确认，未纳入审批表；审批有效期内未处理的记录不会主动清理；桌面端 `exec_command` 未设置默认超时（保持原有行为）。
- 主机编辑与测试连接（v0.7.0）：`App::update_host(HostUpdate)` 支持部分更新；凭据语义为 `password=Some` 切密码认证、`identity_file=Some` 切私钥认证、均 `None` 保持原凭据（可单独设置/更新私钥口令）；切换认证类型后 best-effort 删除旧 vault 密文。`App::test_connection_draft(TestHostInput)` 用于表单未保存参数测试：传 `password`/`identity_file` 直接测，传 `existing_id` 且未传新凭据时复用已存凭据；测试同样走主机密钥校验（未知指纹会触发确认），但不写入/改动主机记录、不触发预警。CLI 新增 `host edit`，`host test` 扩展未保存参数测试（`saved:false`）。
- 桌面端增强：统一左侧实例栏 + 无遮罩可拖动弹窗；云平台与主机资产合并（扩展资源标签、ECS 挂载详情、全部云账号范围）；工作台主机拖拽多选与批量编辑（名称/IP 除外，一致预填、不一致留空并统一更新）；注册配置中心左右分栏服务筛选；消息中心独立模块（纯提示/交互、已读未读、时间/页面/等级、气泡概要、本次使用不再提示）；架构视图为纵向单页布局（区域容器、SSH 状态标签与 SSH 内部信息、悬浮详情/筛选/缩放/概览、非卡片元素不展示 KMS/密钥对/运维主机）。
- 文档拆分（v1.0.0）：`README.md` 面向用户/技术主管（下载、核心功能、安全性、重要链接）；`docs/product.md` 面向有产品思维的研发（理念、方向、判断标准）；`docs/architecture.md`（本文件）面向纯研发（架构、技术选型、代码约定、发布流程）。
- 消息中心持久化（v1.0.0）：消息存 SQLite `messages` 表，后端分页 + 筛选 + 全局计数；重启后历史保留、交互动作变禁用态（`staleActions`）；"本次使用不再提示"仍为会话级（sessionStorage）并同步将库内同 key 消息标为已读。
- 安装包与自动更新（v1.0.0）：NSIS 中文向导、默认 `D:\Program Files\Mediterranean`（无 D 盘回退 C 盘）、GitHub Releases + `latest.json` + tauri-plugin-updater 启动自动更新、安装包签名校验；GitHub Actions 手动发布工作流。限制：自动更新依赖 GitHub Release 网络可达（受限网络可能检测失败，失败静默）；安装为 perMachine，更新安装时会触发管理员权限提示；仅构建 Windows x64 产物；私有签名密钥需自行备份。
- 预警：Webhook 与飞书投递经本地 HTTP 捕获服务器端到端验证（签名头/签名公式/冷却抑制/自动触发/历史保留）；未连接真实飞书开放平台（请求格式按官方自定义机器人签名算法实现，接入真实机器人地址即可；如遇响应字段差异需微调）。规则仅支持新增/删除（不可编辑）；无静默时段/重试/升级。
- 云平台：已支持多类扩展资源同步（EVS/EIP/ELB/监听器/证书/HSS/RDS/DCS/RocketMQ/SMN/OBS/KMS/VPC/子网/安全组）与主机资产合并视图；真实云 API 仍建议用实际账号复核费用字段/华为 project_id；仅支持 AK/SK 长期凭据。
- 注册中心：仅 Nacos v1 OpenAPI（自动遍历命名空间、分组与服务/配置）；真实 Nacos 鉴权/版本行为未实测；Consul/Eureka/K8s 未接入。
- 架构视图：单页纵向流向（非无限画布）；KMS 密钥、SSH 密钥对与运维主机卡片不单独展示（SSH 状态/内部信息通过 ECS 卡片标签进入）；云监控指标当前仅华为云 Cloud Eye 接入，其余依赖主机 SSH 快照；流量采样受 SSH 可达性与策略限制。
- 消息中心：历史消息已持久化（SQLite）并分页；但消息的交互动作回调不持久化（重启后仅显示禁用标签），"本次使用不再提示"为会话级（重开应用恢复）。
- 策略引擎为静态 shell 归一层：能拆解引号/转义/变量空替换/花括号展开/命令替换拼接/包装器/嵌套 shell 等常见混淆；但无法静态还原脚本文件内容、运行时变量拼接（`a=rm; $a -rf /` 由 `confirm-dynamic-command` 人工确认）、任意命令替换输出（`confirm-command-substitution` 人工确认）、解释器内联代码/动态 shell/管道进 shell 或解释器（人工确认）、`sed e`/`tar` 外部命令钩子（人工确认）。

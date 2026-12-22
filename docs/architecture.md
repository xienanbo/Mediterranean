# Mediterranean 架构说明（M0）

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
| `crates/domain` | `domain` | `Host`、`AuthMethod`、`KnownHost`、`ModuleInfo/ModuleParam`、`PolicyRule/Effect/Decision/CheckInput`、`DomainEvent` | serde、uuid、chrono |
| `crates/ports` | `ports` | `HostRepository`、`KnownHostsStore`、`CredentialVault`、`PolicyEngine`、`Transport`、`HostKeyVerifier`、`HostKeyApprover`、`Confirmer`、`EventSink`、`PortError` | async-trait、tokio、thiserror |
| `crates/application` | `application` | `App` 用例：`hosts/exec/open_shell/check_policy/policy_rules/vault_*/known_hosts/import_ssh_config/run_module/cloud/registry/architecture/alert`；按领域拆分子模块：`architecture/{mod,graph,config_edges,runtime}.rs`（架构图用例入口、纯拓扑构图、Nacos 配置引用推导、云监控+SSH 运行时流量）、`modules/`（system-overview/log-view/files/arthas/runtime-snapshot）；`KnownHostsVerifier`；`EventBus`（broadcast）；ssh config 解析器 | domain、ports、tokio、directories |
| `crates/adapter-store` | `adapter_store` | `SqliteStore`：SQLite（sqlx）实现 `HostRepository`、`KnownHostsStore`、`CloudStore`（账号/实例/扩展资源/费用）、`RegistryStore`（源/实例/配置）、`AlertStore`（渠道/规则/历史/冷却） | sqlx(sqlite, runtime-tokio) |
| `crates/adapter-vault` | `adapter_vault` | `FileVault`：`vault.bin` 加解密，主密钥由 `keyring` 托管 | chacha20poly1305、keyring、rand、base64 |
| `crates/adapter-policy` | `adapter_policy` | `TomlPolicy`：内置规则 + `policy.toml` 自定义规则；命令视图归一化（去引号/转义、`$IFS`、分隔符拆分、包装器剥离、嵌套 shell 递归、路径 basename） | regex、toml |
| `crates/adapter-ssh` | `adapter_ssh` | `SshClient`：russh 连接/认证/exec/PTY shell；`check_server_key` 回调 `HostKeyVerifier` | russh 0.66（ring 后端）、tokio |
| `crates/adapter-cloud-common` | `cloud_common` | HTTP 客户端、RFC3986 编码、SHA/HMAC/base64 工具 | reqwest(rustls)、hmac、sha2、sha1、hex |
| `crates/adapter-cloud-aliyun` | `adapter_cloud_aliyun` | `AliyunCloud`：RPC HMAC-SHA1；ECS DescribeInstances/DescribeRegions + BSS QueryAccountBill | reqwest、serde_json、uuid |
| `crates/adapter-cloud-huawei` | `adapter_cloud_huawei` | `HuaweiCloud`：SDK-HMAC-SHA256；IAM 取 project_id + ECS servers/detail + BSS res-fee-records | reqwest、serde_json、hex |
| `crates/adapter-cloud-tencent` | `adapter_cloud_tencent` | `TencentCloud`：TC3-HMAC-SHA256；CVM DescribeInstances + Billing DescribeBillSummaryByProduct | reqwest、serde_json、hex |
| `crates/adapter-registry-nacos` | `adapter_registry_nacos` | `NacosRegistry`：v1 OpenAPI 登录鉴权、catalog/services 分页、instance/list、config 分页；解析 v1/v2 hosts | reqwest、serde_json |
| `crates/adapter-notify` | `adapter_notify` | `WebhookNotifier`（JSON + HMAC-SHA256 签名头）、`FeishuNotifier`（文本消息 + 可选 timestamp/sign 签名校验） | reqwest、serde_json、hex |
| `crates/bootstrap` | `bootstrap` | 数据目录定位、目录初始化、装配 `App` | 上述全部 + directories |
| `crates/cli` | 二进制 `mediterranean` | clap 命令解析、JSON 信封、退出码、TTY 提示、自描述 manifest 生成 | clap、serde_json |
| `desktop/src-tauri` | `mediterranean_desktop_lib` | Tauri 命令、会话管理、确认弹窗桥接、事件通道转发 | tauri 2 |

## 3. 核心流程

### 3.1 程序化命令执行（策略门）

```
CLI(exec) / GUI exec_command / 未来模块 / AI
        │
        ▼
App::exec_command(host_ref, command)
  1. resolve_host（先按 id 再按 name）
  2. PolicyEngine.evaluate(PolicyCheckInput{command, host_name, host_tags})
       ├─ Deny          → 发布 PolicyDenied 事件 → AppError::PolicyDenied（CLI 退出 4）
       ├─ RequireConfirm → Confirmer.confirm(...)
       │                   ├─ Approved   → 继续
       │                   ├─ Denied     → AppError::ConfirmationDenied（退出 3）
       │                   └─ Unavailable → AppError::ConfirmationRequired（退出 3，非交互终端）
       └─ Allow         → 继续
  3. build_target：从 Vault 取密码/私钥口令，组装 SshTarget
  4. Transport::exec → SSH exec 收集 stdout/stderr/exit_code
  5. 发布 CommandExecuted 事件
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

### 3.3 触发式执行（确认弹窗）

- 端口 `Confirmer::confirm(ConfirmRequest{host_name, command, rule_id, reason}) -> ConfirmOutcome`。
- CLI：TTY 交互 `y/N`；非 TTY → `Unavailable`。
- 桌面端：`DesktopPrompts` 发送 `prompt://request {id, kind, title, message}`，前端监听后调用 `respond_prompt(id, approved)` 回填 oneshot。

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

桌面端 IPC 命令清单：`list_hosts`、`add_host`、`update_host`、`remove_host`、`test_host`、`test_host_draft`、`policy_rules`、`exec_command`、`open_shell`、`write_session`、`resize_session`、`close_session`、`respond_prompt`、`import_ssh_config`、`list_known_hosts`、`remove_known_host`、`module_list`、`run_module`、`list_cloud_accounts`、`add_cloud_account`、`update_cloud_account`、`remove_cloud_account`、`test_cloud_account`、`test_cloud_account_draft`、`sync_cloud`、`list_cloud_instances`、`list_cloud_resources`、`get_cloud_cost`、`list_registry_sources`、`add_registry_source`、`update_registry_source`、`remove_registry_source`、`test_registry_source`、`test_registry_source_draft`、`sync_registry`、`list_registry_instances`、`list_registry_services`、`list_registry_configs`、`get_architecture_graph`、`get_architecture_runtime`、`list_notification_channels`、`add_notification_channel`、`remove_notification_channel`、`list_alert_rules`、`add_alert_rule`、`remove_alert_rule`、`send_test_alert`、`test_notification_channel`、`list_alerts`。

M1 桌面端：多会话标签（每个标签一个常驻 `TerminalPane`，切换仅显示/隐藏并在激活时 `fit+focus`）；快速执行条复用 `exec_command` 策略门与确认弹窗；已知主机/策略规则入口固定在会话标签栏右侧；导入 `~/.ssh/config` 结果进入消息中心。

### 3.5 Shell 程序模块（M2）

- 元数据：`domain::ModuleInfo { name, description, risk, params: Vec<ModuleParam>, notes }`；`application::builtin_modules()` 返回内置 5 个模块（`system-overview` / `log-view` / `files` / `arthas` / `runtime-snapshot`），同时嵌入 CLI `manifest` 输出；`mediterranean module list` 和桌面 `module_list`/`run_module` 共用同一份定义。
- 执行：`App::run_module(host_ref, name, params)` → 各模块构造远程命令 → 一律经 `App::exec_command`（策略门 + 人工确认 + 主机密钥校验）。参数统一做 POSIX shell 单引号转义（`sh_quote`），路径支持 `~` → `$HOME`（`sh_path_expr`）。
- `system-overview`：单次 exec 执行只读脚本，按 `__SEC_*__` 分节输出 `/proc`、`df`、`ps`、`ss` 信息并由 Rust 解析为结构化 JSON。
- `log-view`：`tail -n` 后用 Rust 做不区分大小写的关键字过滤。
- `files`：`list` 用 `find -printf`（不递归、限 500 项）；`download` 先用 `stat -L -c` 校验普通文件与大小上限，再 `base64 -w 0` 回传并在本地解码写入（默认下载目录、重名加序号；上限默认 5 MiB / 硬上限 20 MiB）。
- `arthas`：`status` 只读检测 `java -version`、`jps -l`、`ps` 中 comm=java 的进程、常见路径的 `arthas-boot.jar`；`command` 通过 `java -jar <arthas_boot_jar> -c '<cmd>' <pid>` 批量执行，输出去 ANSI 转义。策略新增内置规则 `confirm-arthas`（匹配 `java -jar ... arthas`）确保命令执行必须人工确认，且不会误伤 status 检测脚本。
- `runtime-snapshot`：只读采样约 1 秒，读取 `/proc/stat`、`/proc/meminfo`、`/proc/net/sockstat`、`/proc/diskstats`、`/proc/net/dev`、`ss -Htinp state established`，经两次采样差分解析 CPU/内存/磁盘 IO/网络速率与每条 TCP 连接速率（含进程/pid），供架构运行时指标与 SSH 内部信息使用。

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
| `App.tsx` | 应用外壳与工作台编排（导航、多会话终端、工作台侧栏、全局消息中心 Provider/Rail、确认弹窗） |
| `Sidebar.tsx` | 所有左侧实例栏共享原语：可拖动记忆宽度、`SidebarPanel`、`ContextMenu`、无遮罩可拖动 `Modal` |
| `MessageCenter.tsx`（门面） + `message-center/` | 独立消息中心模块：`types.ts`（消息契约）、`constants.ts`（等级样式/自动消失策略）、`icons.tsx`、`context.tsx`（Provider/Context/气泡栈/会话静默/动作执行）、`MessageCenterUI.tsx`（消息中心面板/消息卡/左侧窄栏入口） |
| `ArchitectureView.tsx` + `architecture/` | 架构页容器与领域模块：`types.ts` 拓扑/运行时/注册配置类型；`constants.ts` 类型/连线/属性字典；`icons.tsx` 象形图标与品牌色；`ui.tsx` 状态点/徽标/迷你仪表/流量数字；`layout.ts` 纵向单页布局与容器/嵌入计算；`edgeRouting.ts` 正交通道连线路由；`NodeCard.tsx` 各类节点卡片（memo）；`DetailPanel.tsx` 悬浮节点详情（含 SSH 内部信息）；`Minimap.tsx` 可折叠半透明概览（独立滚动监听）；`ViewOverlays.tsx` 右上角图例/筛选与左下角缩放/全屏悬浮控件 |
| `CloudView.tsx` + `cloud/` | 云平台/主机资产合并页；`cloud/model.ts` 数据类型/格式化/字段提取，`cloud/CloudAccountForm.tsx` 账号弹窗表单 |
| `RegistryView.tsx` + `registry/` | 注册配置中心页；`registry/model.ts` 类型/key 计算，`registry/RegistrySourceForm.tsx` 连接弹窗表单 |
| `workspace/` | 工作台主机表单 `HostForms.tsx`（单台/批量）、`TerminalPane.tsx`（xterm 会话）、`types.ts`（Host 模型） |
| `shell/` | `WindowControls.tsx` 无边框窗口最小化/最大化/关闭控制 |
| `lib/` | `format.ts` 共享格式化（时间/速率/容量/脱敏/解析），`ui.ts` 共享表单与按钮样式常量 |
| `AlertsView.tsx` / `Toolbox.tsx` / `CodeBlock.tsx` | 预警中心、工作台工具箱、代码块与终端输出高亮 |

**消息中心契约（所有页面统一遵守）**：
- 发送：页面使用 `useMessageNotifier()` 获取稳定 `notify(input: NotifyInput)`；避免订阅消息列表导致页面重渲染。
- `NotifyInput` 字段：`level`（`info | success | warning | error`）、`title`、`summary`（气泡概要，缺省截取自 content）、`content`（完整正文）、`page` + `pageId`（来源页面，可跳转；`pageId` 对应 `workspace/cloud/registry/architecture/alerts`）、`key`（去重与静默键：同 key 原地更新并重新未读）、`actions?: MessageAction[]`（存在即交互消息，纯提示不传）、`muteable`、`autoDismissMs`、`toast`。
- 消费 UI：全局 Provider 渲染右上角气泡栈（纯提示按等级自动消失，错误常驻）；左侧窄栏图形入口带未读角标；消息中心面板支持全部/未读/交互筛选、已读未读切换、全部已读/清除已读、按页面跳转、操作执行、删除。
- 「本次使用不再提示」：按 `key` 写入 `sessionStorage`，本次运行静默后续同 key 消息并标记已有消息已读；重开应用恢复。
- 现状：工作台、云平台、注册配置中心、架构、预警均通过该模块输出成功/警告/错误/交互消息；架构运行时采集提示/失败已从页面内联移除，进入消息中心并支持「重新采集」交互动作。

**架构视图性能与交互要点**：
- 单页纵向流向 + 自动适宽缩放；节点卡片 `React.memo`，选中切换只重渲染受影响卡片；概览图滚动状态内聚在 `Minimap` 内并用 rAF 节流，避免滚动触发整页重渲染。
- 节点详情为悬浮面板，不改变画布布局宽度；缩放/全屏与图例/筛选为半透明悬浮控件，悬停/操作恢复不透明；`Ctrl+滚轮`放大以鼠标焦点为中心、缩小保持居中。

## 4. 数据与安全

### 4.1 数据目录

默认由 `directories::ProjectDirs::from("dev", "Mediterranean", "Mediterranean")` 决定（Windows 为 `%APPDATA%\Mediterranean\Mediterranean\data`，由 `ProjectDirs::from("dev","Mediterranean","Mediterranean").data_dir()` 决定），`--data-dir` 可覆盖。

- `mediterranean.db`（SQLite WAL）：
  - `hosts(id PK, name UNIQUE, address, port, username, auth_json, tags_json, created_at, updated_at)`；`auth_json` 仅存 `AuthMethod` 引用（`host:<id>:password` / `host:<id>:passphrase`），不存明文。
  - `known_hosts(host, port, fingerprint, updated_at, PK(host,port))`。
- `vault.bin`：`24B nonce || XChaCha20-Poly1305(JSON map<string,string>)`；原子写入（临时文件 + 替换）。
- `policy.toml`：自定义规则（首次启动写入模板）。
- 主密钥：`keyring` 服务名 `Mediterranean` / 用户名 `vault-master-key`；无钥匙串时降级 `master.key`。

### 4.2 CLI 自描述（manifest）

`mediterranean manifest` 直接遍历 clap `Command` 树生成 JSON：
- 顶层：`schema_version`、`name`、`version`、`usage`、`conventions`、`output_envelope`、`exit_codes`、`risk_levels`、`commands`。
- 每个节点：`path`、`summary`、`risk`（low/medium/high）、`args[{name,long,short,help,required,takes_value,value_name,possible_values,global}]`、`subcommands`；`exec` 标记 `requires_policy_gate` 与 `requires_host_key_trust`。
- 保证「实际命令 = 自描述」不漂移。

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
| 测试 | cargo test + Python paramiko 冒烟测试 | 真实 SSH 协议端到端覆盖 | mockito、proptest |

## 6. 扩展点（后续里程碑）

- **RegistryProvider**：已实现 Nacos v1 OpenAPI（自动遍历命名空间/分组、服务/实例/配置 + 主机/服务关联）；trait 预留 Consul/Eureka/K8s。
- **ShellModule**：模块清单自描述 + 经策略门执行；当前为 application 内置（system-overview/log-view/files/arthas/runtime-snapshot），后续可抽外部插件。
- **Notifier**：通用 webhook + 飞书机器人（签名校验），规则匹配与冷却去重；后续可增加静默时段/重试/升级。
- **TrafficSource**：当前架构流量来源为 SSH 主机 `runtime-snapshot` 的 established TCP 套接字采样（`ss -Htinp` + `/proc` 计数差分），后续可接 VPC Flow Log 或云厂商监控。

## 7. 状态与已知限制（M0–M5 路线图完成，v0.7.0 持续增强）

- 主机编辑与测试连接（v0.7.0）：`App::update_host(HostUpdate)` 支持部分更新；凭据语义为 `password=Some` 切密码认证、`identity_file=Some` 切私钥认证、均 `None` 保持原凭据（可单独设置/更新私钥口令）；切换认证类型后 best-effort 删除旧 vault 密文。`App::test_connection_draft(TestHostInput)` 用于表单未保存参数测试：传 `password`/`identity_file` 直接测，传 `existing_id` 且未传新凭据时复用已存凭据；测试同样走主机密钥校验（未知指纹会触发确认），但不写入/改动主机记录、不触发预警。CLI 新增 `host edit`，`host test` 扩展未保存参数测试（`saved:false`）。
- 桌面端增强：统一左侧实例栏 + 无遮罩可拖动弹窗；云平台与主机资产合并（扩展资源标签、ECS 挂载详情、全部云账号范围）；工作台主机拖拽多选与批量编辑（名称/IP 除外，一致预填、不一致留空并统一更新）；注册配置中心左右分栏服务筛选；消息中心独立模块（纯提示/交互、已读未读、时间/页面/等级、气泡概要、本次使用不再提示）；架构视图为纵向单页布局（区域容器、SSH 状态标签与 SSH 内部信息、悬浮详情/筛选/缩放/概览、非卡片元素不展示 KMS/密钥对/运维主机）。
- 打包：NSIS 安装包 + CLI sidecar（`test/prepare_sidecar.py` + `cd desktop && pnpm tauri build` → `target/release/bundle/nsis/Mediterranean_0.7.0_x64-setup.exe`；无安装包发布可用 `pnpm tauri build --no-bundle` 生成独立 exe）。
- 预警：Webhook 与飞书投递经本地 HTTP 捕获服务器端到端验证（签名头/签名公式/冷却抑制/自动触发/历史保留）；未连接真实飞书开放平台（请求格式按官方自定义机器人签名算法实现，接入真实机器人地址即可；如遇响应字段差异需微调）。规则仅支持新增/删除（不可编辑）；无静默时段/重试/升级。
- 云平台：已支持多类扩展资源同步（EVS/EIP/ELB/监听器/证书/HSS/RDS/DCS/RocketMQ/SMN/OBS/KMS/VPC/子网/安全组）与主机资产合并视图；真实云 API 仍建议用实际账号复核费用字段/华为 project_id；仅支持 AK/SK 长期凭据。
- 注册中心：仅 Nacos v1 OpenAPI（自动遍历命名空间、分组与服务/配置）；真实 Nacos 鉴权/版本行为未实测；Consul/Eureka/K8s 未接入。
- 架构视图：单页纵向流向（非无限画布）；KMS 密钥、SSH 密钥对与运维主机卡片不单独展示（SSH 状态/内部信息通过 ECS 卡片标签进入）；云监控指标当前仅华为云 Cloud Eye 接入，其余依赖主机 SSH 快照；流量采样受 SSH 可达性与策略限制。
- 消息中心：消息列表仅保存在当前运行内存，静默 key 存于 sessionStorage（仅本次运行有效）；消息历史不持久化。
- Shell 模块为 application 内置（尚未抽出 `ShellModule` 插件 trait / 外部 crate）；文件传输走 SSH exec + `find/stat/base64`；日志查看为快照 tail；Arthas 助手依赖主机已有 `arthas-boot.jar`；不支持 ssh-agent。
- 策略引擎为静态 shell 归一层：能拆解引号/转义/变量空替换/花括号展开/命令替换拼接/包装器/嵌套 shell 等常见混淆；但无法静态还原脚本文件内容、运行时变量拼接（`a=rm; $a -rf /` 由 `confirm-dynamic-command` 人工确认）、任意命令替换输出（`confirm-command-substitution` 人工确认）、解释器内联代码/动态 shell/管道进 shell 或解释器（人工确认）、`sed e`/`tar` 外部命令钩子（人工确认）。

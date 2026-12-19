# Mediterranean

跨平台桌面运维工作台（Rust 核心 + Tauri 2 GUI + CLI），面向不太熟悉 Linux 的后端/新手程序员做可视化日常运维；**自身不集成 AI**，只提供 `CLI + JSON + 自描述文件` 让 AI 灵活调用，所有程序化执行统一经过安全策略拦截。

- 当前版本：**v0.7.0**：主机编辑（字段/凭据切换、旧密文清理）+ 添加/编辑表单内「测试连接」（支持未保存参数与复用已存凭据）+ 刷新主机列表；M0–M5 路线图全部完成（预警推送、云平台、注册中心、架构视图、Shell 模块）
- 历史：M4 注册中心 Nacos + 架构视图；M3 云平台（阿里云/华为云/腾讯云实例+费用+主机关联）；M2 Shell 程序模块 + 工具箱；M1 导入 `~/.ssh/config`、已知主机、多会话标签、快速执行、NSIS 安装包 + CLI sidecar
- 详细架构与设计：[docs/architecture.md](docs/architecture.md)
- 自描述清单：[manifest/mediterranean.manifest.json](manifest/mediterranean.manifest.json)

## 快速开始

前置：Rust（stable，VS 2022 BuildTools / MSVC）、Node.js 20+、pnpm、Python 3（仅测试脚本用，需要 `paramiko`）。

```bash
# 1) 构建并运行 CLI
cargo build -p mediterranean-cli
# 产物：target/debug/mediterranean(.exe)

# 2) 单元测试
cargo test -p mediterranean-adapter-policy -p mediterranean-application \
  -p mediterranean-adapter-cloud-common -p mediterranean-adapter-cloud-aliyun \
  -p mediterranean-adapter-cloud-huawei -p mediterranean-adapter-cloud-tencent \
  -p mediterranean-adapter-registry-nacos -p mediterranean-adapter-notify

# 3) 端到端冒烟测试（本地 paramiko SSH mock + 本地 HTTP 捕获服务器；不调用真实云 API / Nacos / 飞书）
python3 test/smoke_cli.py

# 4) 重新生成自描述文件（含命令树 + modules 参数定义）
target/debug/mediterranean manifest > manifest/mediterranean.manifest.json

# 5) 桌面端开发运行
cd desktop
pnpm install
pnpm tauri dev        # 开发模式（Vite + Tauri）
pnpm build            # 仅构建前端

# 6) 打包安装包（NSIS）与 CLI sidecar
python3 test/prepare_sidecar.py     # 构建 release CLI → desktop/src-tauri/binaries/mediterranean-<triple>.exe
cd desktop && pnpm tauri build       # 产物：target/release/bundle/nsis/Mediterranean_<version>_x64-setup.exe

# 7) 复制独立程序到 bin/ 并创建/更新桌面快捷方式（按版本命名，不覆盖运行中的旧版）
python3 test/make_desktop_shortcut.py
```

> 本机环境提示：仓库中 `russh` 使用 `ring` 后端、`reqwest` 使用 `rustls-tls`，不需要 NASM/OpenSSL 原生构建链。
> 若 crates.io 下载慢，可在 `~/.cargo/config.toml` 配置 rsproxy 镜像（中国区）；rustup 同理可用 `RUSTUP_DIST_SERVER=https://rsproxy.cn`。

## 目录结构

```
Mediterranean/
├─ Cargo.toml                 # Rust workspace（version 0.7.0）
├─ crates/
│  ├─ domain/                 # 领域模型（Host / KnownHost / ModuleInfo / Cloud* / PolicyRule / DomainEvent）
│  ├─ ports/                  # 端口 trait 契约（仓储、凭据库、策略、传输、确认提示、事件、CloudProvider/CloudStore）
│  ├─ application/            # 用例编排 App：主机、策略门、known_hosts、ssh config 导入、密钥校验、
│  │                          #   事件总线、内置 Shell 模块（modules/）、云账号/同步/费用/自动关联（cloud.rs）
│  ├─ adapter-store/          # SQLite 适配器（sqlx）：hosts、known_hosts、cloud_accounts/instances/costs
│  ├─ adapter-vault/          # 加密凭据库：系统钥匙串 + XChaCha20-Poly1305
│  ├─ adapter-policy/         # 声明式策略引擎（内置高危规则 + policy.toml 自定义规则）
│  ├─ adapter-ssh/            # russh SSH 传输：exec / 交互 shell(PTY) / 主机密钥回调
│  ├─ adapter-cloud-common/   # 云适配器公共库：HTTP 客户端、RFC3986 编码、HMAC/SHA 工具
│  ├─ adapter-cloud-aliyun/   # 阿里云：RPC HMAC-SHA1 签名，ECS 实例 + BSS 账单
│  ├─ adapter-cloud-huawei/   # 华为云：SDK-HMAC-SHA256 签名，ECS 实例 + BSS 费用记录
│  ├─ adapter-cloud-tencent/  # 腾讯云：TC3-HMAC-SHA256 签名，CVM 实例 + Billing 产品汇总
│  ├─ adapter-registry-nacos/ # Nacos v1 OpenAPI：登录鉴权、服务列表分页、实例列表
│  ├─ adapter-notify/         # 通知适配器：通用 webhook（HMAC 签名）、飞书机器人（签名校验）
│  ├─ bootstrap/              # 组合根：装配各 adapter、云/Nacos provider 与通知 notifier
│  └─ cli/                    # CLI 入口 `mediterranean` + 自描述 manifest 生成
├─ desktop/
│  ├─ src/                    # React + TypeScript + Vite + Tailwind + xterm.js 前端
│  │  ├─ App.tsx              # 顶栏导航（工作台/云平台）、主机/多会话标签/快速执行/已知主机/策略面板
│  │  ├─ Toolbox.tsx          # M2 工具箱（系统概览/日志查看/文件下载/Arthas 助手）
│  │  ├─ CloudView.tsx        # M3 云平台视图（云账号、实例表、关联主机、费用）
│  │  ├─ RegistryView.tsx     # M4 注册中心视图（Nacos 源、服务、实例、关联主机）
│  │  ├─ ArchitectureView.tsx # M4 架构视图（SVG 分层拓扑图 + 节点详情）
│  │  └─ AlertsView.tsx       # M5 预警中心（渠道/规则/历史/测试）
│  ├─ src-tauri/              # Tauri 2 后端：IPC 命令、会话管理、确认弹窗桥接、打包配置
│  └─ dist/                   # 前端构建产物（内嵌进 release 可执行文件）
├─ bin/                       # 桌面端独立可执行文件（按版本命名）+ 图标
├─ manifest/                  # 生成的自描述文件（commands + modules）
├─ docs/architecture.md       # 架构、安全模型、扩展点、路线图
├─ test/                      # 单元/冒烟测试、SSH mock 服务器、sidecar/快捷方式脚本
└─ log/                       # 运行日志目录
```

## CLI 用法（AI 调用入口）

所有业务命令支持 `--json`（全局参数），输出统一信封：

```json
{
  "ok": true,
  "data": {},
  "error": null,
  "meta": { "version": "0.7.0", "elapsed_ms": 12, "timestamp": "2026-12-16T05:00:00Z" }
}
```

失败时 `ok=false`、`data=null`、`error={code, message}`。退出码：

| 退出码 | 含义 |
|---|---|
| 0 | 成功 |
| 1 | 一般错误（not_found / ssh_error / host_key_error / vault_error / storage_error / cloud_error / internal_error） |
| 2 | 参数或输入非法（invalid_input，也用于 clap 解析错误） |
| 3 | 需要人工确认（confirmation_required）或人工拒绝（confirmation_denied） |
| 4 | 被策略拒绝（policy_denied） |

### 主机 / 安全相关

```bash
M=target/debug/mediterranean

$M --json host add --name web-1 --address 10.0.0.8 --port 22 --username root --password '***' --tags prod,web
$M --json host add --name key-1 --address 10.0.0.9 --username root --identity-file ~/.ssh/id_ed25519
$M --json host list
$M --json host edit web-1 --address 10.0.0.18 --tags prod,web,new   # 仅改给出的字段；不传凭据 = 保持原凭据
$M --json host edit web-1 --identity-file ~/.ssh/id_ed25519        # 切换为私钥认证（清理旧密码密文）
$M --json host edit key-1 --passphrase '***'                      # 为现有私钥设置/更新口令
$M --json host test web-1                                         # 测试已保存主机
$M --json host test --address 10.0.0.8 --username root --password '***'  # 测试未保存参数（不落库）
$M --json host test web-1 --address 10.0.0.18 --username root     # 用已存凭据测试修改后的参数
$M --json host import                                             # 从 ~/.ssh/config 导入
$M --json host import                     # 从 ~/.ssh/config 导入
$M --json host import --file ./ssh_config
$M --json exec --host web-1 --cmd "tail -n 100 /var/log/app.log"
$M --json policy check --cmd "systemctl restart nginx" --host web-1
$M --json policy list
$M --json known-hosts list
$M --json known-hosts remove 10.0.0.8 --port 22
$M --json vault set aliyun:ak '***'
$M --json vault list
```

### Shell 程序模块（M2）

```bash
$M --json module list
$M --json module run system-overview --host web-1
$M --json module run log-view --host web-1 --params '{"path":"/var/log/syslog","lines":200,"keyword":"error"}'
$M --json module run files --host web-1 --params '{"action":"list","path":"/var/log"}'
$M --json module run files --host web-1 --params '{"action":"download","path":"/var/log/syslog","local_path":"D:/logs/syslog"}'
$M --json module run arthas --host web-1 --params '{"action":"status"}'
$M --json module run arthas --host web-1 --params '{"action":"command","pid":1234,"command":"dashboard -n 1"}'
```

| 模块 | 说明 | 风险 | 参数 |
|---|---|---|---|
| `system-overview` | 主机名/内核/运行时间/负载/CPU/内存/磁盘/CPU 前 10 进程/监听端口 | low | 无 |
| `log-view` | 查看远程日志末尾 N 行，按关键字（不区分大小写）过滤 | low | `path`(必填)、`lines`(默认 200，1-5000)、`keyword` |
| `files` | `action=list` 列目录；`action=download` 下载到本机（默认下载目录，重名加序号） | medium | `action`(必填)、`path`、`local_path`、`max_bytes`(默认 5 MiB，最大 20 MiB) |
| `arthas` | `action=status` 检测 Java/jps/进程/arthas-boot.jar；`action=command` 用 `arthas-boot.jar -c` 批量执行 | high | `action`、`pid`、`command`、`jar` |

模块执行全部走 `App::exec_command` 策略门；`arthas action=command` 命中内置 `confirm-arthas` 规则需人工确认（CLI 非交互 → 退出码 3；GUI → 弹窗）。

### 云平台（M3）

```bash
# 添加账号（secret 仅存加密凭据库；列表/输出绝不返回 secret）
$M --json cloud account add --name ali-prod --provider aliyun \
   --access-key-id LTAI... --secret-access-key '***' --regions cn-hangzhou,cn-shanghai
$M --json cloud account add --name hw-prod --provider huawei --access-key-id HW... --secret-access-key '***'
$M --json cloud account add --name tc-prod --provider tencent --access-key-id TC... --secret-access-key '***'
$M --json cloud account list
$M --json cloud account remove ali-prod

# 同步实例（指定账号或全部账号；--period 时同时查询该账期费用）
$M --json cloud sync --account ali-prod
$M --json cloud sync --account ali-prod --period 2026-11
$M --json cloud sync --period 2026-11

# 已同步实例（含与主机的自动关联结果）
$M --json cloud instances
$M --json cloud instances --account ali-prod

# 费用查询（默认命中本地缓存；--refresh 强制刷新）
$M --json cloud cost --account ali-prod --period 2026-11
$M --json cloud cost --account ali-prod --period 2026-11 --refresh
```

| 云厂商 | 签名方式 | 实例 API | 费用 API | 地域 |
|---|---|---|---|---|
| 阿里云 `aliyun` | RPC HMAC-SHA1 (SignatureVersion 1.0) | ECS `DescribeInstances`（2014-05-26），自动分页 | BSS `QueryAccountBill`（2017-12-14），按产品汇总应付金额 (`PretaxAmount`) | 未指定时先 `DescribeRegions` 自动发现 |
| 华为云 `huawei` | SDK-HMAC-SHA256 | IAM `ListProjects` 取 project_id → ECS `GET /v1/{project_id}/servers/detail`（分页） | BSS `GET /v2/bills/customer-bills/res-fee-records`（`cycle=YYYY-MM`，`bill_type=1`，分页） | 未指定时默认 `cn-north-4, cn-east-3, cn-south-1, cn-southwest-2` |
| 腾讯云 `tencent` | TC3-HMAC-SHA256 | CVM `DescribeInstances`（2017-03-12，Limit/Offset 分页） | Billing `DescribeBillSummaryByProduct`（2018-07-09，按产品汇总现金+代金券+赠送+转移支付） | 未指定时默认 `ap-guangzhou, ap-shanghai, ap-beijing, ap-chengdu, ap-nanjing` |

- 统一实例模型：`instance_id / name / region / zone / instance_type / status / public_ip / private_ip / os_name / tags / fetched_at`。
- **实例与主机自动关联**（读取时动态计算，始终与当前主机一致）：公网 IP 匹配（`public_ip`）→ 内网 IP 匹配（`private_ip`）→ 主机名等于实例名或实例 ID（`name`）。结果附带 `linked_host_id / linked_host_name / link_reason`。
- 凭证：`cloud:<account_id>:secret` 加密存于 `vault.bin`；`cloud_accounts` 只保存 `access_key_id` 与地域列表。
- 费用结果按 `(account_id, period)` 缓存到 `cloud_costs` 表。

> ⚠️ 说明：当前环境没有真实云账号凭据，三家 adapter 的**签名算法、请求构造、响应解析**已用固定向量与样例报文单测覆盖，CLI 的账号管理、实例存储与主机关联已端到端验证；但**真实云 API 的端到端调用尚未实测**（尤其华为 IAM 取 project_id / BSS 费用字段、腾讯 Billing 账单字段可能需按实际返回微调）。

### 注册中心 Nacos 与架构视图（M4）

```bash
# 添加 Nacos 源（地址可带 /nacos 后缀，会自动规范化；密码仅存加密凭据库）
$M --json registry source add --name nacos-dev --provider nacos \
   --server-url http://127.0.0.1:8848 --namespace dev --group DEFAULT_GROUP \
   --username nacos --password '***'          # 无鉴权则省略 username/password
$M --json registry source list
$M --json registry source remove nacos-dev

$M --json registry sync --source nacos-dev    # 同步服务与实例（不指定则同步全部源）
$M --json registry services --source nacos-dev      # 服务列表 + 健康/总数
$M --json registry instances --source nacos-dev     # 实例列表 + 关联主机

$M --json architecture graph                  # 统一架构拓扑图（nodes + edges）
```

| 项 | 说明 |
|---|---|
| 注册中心协议 | Nacos v1 OpenAPI：`POST /nacos/v1/auth/login`（可选，表单 username/password 取 accessToken）；`GET /nacos/v1/ns/catalog/services`（分页列服务）；`GET /nacos/v1/ns/instance/list`（逐服务取实例，兼容 v1 顶层 `hosts` 与 v2 `data.hosts`） |
| 源配置 | 一个源 = server_url + namespace（空 = public）+ group（默认 `DEFAULT_GROUP`）+ 可选用户名/密码；`server_url` 自动去尾 `/` 与 `/nacos` |
| 实例模型 | `registry_id/namespace/group/service/ip/port/healthy/enabled/weight/cluster/metadata/fetched_at` |
| 自动关联 | 服务实例 IP == 主机地址（`link_reason=ip`）→ 输出 `linked_host_id/linked_host_name` |
| 架构图节点 | `cloud_account / cloud_instance / host / registry / service / service_instance` |
| 架构图边 | `belongs_to`（云实例→云账号）、`hosted_on`（云实例→主机，label 为 public_ip/private_ip/name）、`registered_in`（服务→注册中心）、`instance_of`（实例→服务）、`runs_on`（服务实例→主机，label ip） |

> ⚠️ 说明：当前环境没有真实 Nacos 服务，adapter 的请求构造与响应解析已用样例报文单测覆盖，CLI 源管理/存储/主机关联/架构图生成已端到端冒烟验证；真实 Nacos 的鉴权/版本差异（如开启鉴权、2.x v2 API 行为）需用实际实例复核。

### 预警推送（M5）

```bash
# 通知渠道（secret 仅存加密凭据库；列表只显示 has_secret）
$M --json alert channel add --name ops-hook --kind webhook --url https://example.com/hook --secret '***'
$M --json alert channel add --name feishu-ops --kind feishu --url https://open.feishu.cn/open-apis/bot/v2/hook/xxx --secret '***'
$M --json alert channel list
$M --json alert channel remove feishu-ops

# 预警规则（事件类型为空 = 全部；渠道为空 = 全部渠道；cooldown 默认 300 秒）
$M --json alert rule add --name prod-alerts --event-types policy_denied,host_key_error,cloud_instances_changed --channels ops-hook,feishu-ops --cooldown 300
$M --json alert rule add --name all-events --cooldown 600
$M --json alert rule list
$M --json alert rule remove prod-alerts

# 测试发送：不带 --channel 走规则匹配+冷却；带 --channel 直接测试单个渠道（绕过规则/冷却）
$M --json alert test --message "hello"
$M --json alert test --channel feishu-ops --message "单通道测试"
$M --json alert history --limit 50
```

| 项 | 说明 |
|---|---|
| Webhook | `POST url`，JSON body `{event_type, severity, title, message, timestamp}`；可选签名头 `X-Mediterranean-Signature: sha256=<hex(HMAC-SHA256(secret, 原始body))>`；另有 `X-Mediterranean-Event: <event_type>` 头 |
| 飞书机器人 | `POST url`，JSON `{msg_type:"text", content:{text:"[severity] title\nmessage\n事件: ... · 时间: ..."}}`；配置签名密钥时附加 `timestamp` 与 `sign = base64(HMAC-SHA256(key="{timestamp}\n{secret}", msg=""))`；解析响应 `code`/`StatusCode`，非 0 记为失败 |
| 事件类型 | `policy_denied`（策略拒绝/拦截）、`host_key_error`（主机密钥不匹配/不可信，critical）、`host_connection_failed`（连接测试失败）、`cloud_instances_changed`（同步后相对上次新增/移除实例；首次建立基线不触发）、`registry_health_changed`（新异常/恢复实例）、`test`（手动测试） |
| 触发方式 | 上述业务路径自动调用（策略拦截、主机连接测试、云同步、注册中心同步）；也支持 `alert test` 手动触发 |
| 去重/冷却 | 按 `(rule_id, dedup_key)` 记录上次发送时间；冷却期内同一事件命中只计 `suppressed` 不重复推送。`dedup_key`：`policy_denied:<host_id>:<rule_id>`、`host_key_error:<host_id>`、`host_connection_failed:<host_id>`、云实例增删集合、注册中心健康变化集合、`manual_test` |
| 历史 | 每次未抑制的命中生成 `AlertRecord`（含每条渠道的 `ok/error` 投递结果）并持久化；`alert history` 查看最近 N 条 |

## 桌面端（M1 + M2 + M3 + M4 + M5）

- 顶栏导航：**工作台**（主机/会话/工具）、**云平台**、**注册中心**、**架构**、**预警**。
- 工作台：
  - 主机侧边栏：列表、添加、编辑（✎，修改名称/地址/端口/用户名/标签/凭据）、移除、刷新、导入 `~/.ssh/config`；添加与编辑表单均支持「测试连接」（未保存即可验证 SSH 认证与主机指纹，编辑时留空凭据会复用已存凭据）；
  - 多会话标签、xterm.js 交互终端、快速执行（策略门 + 确认弹窗）；
  - 工具箱：系统概览 / 日志查看 / 文件下载 / Arthas 助手；
  - 已知主机面板、策略规则面板。
- **云平台视图（M3）**：
  - 云账号侧边栏：添加（阿里云/华为云/腾讯云，AK/SK 加密存储、地域可选）、删除（连带清理密文/实例/费用）；
  - 实例列表：实例名/ID/云与地域/状态/公网 IP/内网 IP/规格/关联主机（显示关联原因）；「刷新列表」；
  - 费用：账期输入 + 「查询费用」显示总额与按产品明细；「同步实例 + 费用」一键同步并在失败时展示 `cost_error`。
- **注册中心视图（M4）**：
  - Nacos 源侧边栏：添加（地址/命名空间/分组/可选账号密码）、删除、选择；
  - 服务列表（健康/总数）与服务实例表（地址、健康、启用、集群、关联主机）；「同步服务与实例」「刷新列表」。
- **架构视图（M4）**：
  - SVG 分层拓扑：左→右列为 云账号/注册中心 → 云实例/服务 → 服务实例 → 主机；按类型着色，边按关系着色（带悬停提示）；
  - 类型筛选按钮（显示/隐藏某类节点与相关边）、刷新、节点点击详情（属性表 + 关联关系可跳转）；
  - 关联规则：云实例按公网/内网 IP 或名称匹配主机；服务实例按 IP 匹配主机。
- **预警中心（M5）**：
  - 通知渠道：添加 Webhook / 飞书机器人（URL、可选签名密钥）、列表、单渠道「测试」、删除；
  - 预警规则：名称、事件类型复选（全不选=全部）、通知渠道复选（全不选=全部渠道）、冷却秒数、启用开关、删除；
  - 预警历史：最近 100 条记录（严重级别/事件类型/规则/消息/各渠道投递成功或失败），支持输入消息「发送测试预警」走规则与冷却。

## 数据目录与安全模型

默认数据目录（`--data-dir` 可覆盖）：`%APPDATA%\Mediterranean\Mediterranean\data`（macOS/Linux 为系统应用数据目录）。

| 文件 / 表 | 说明 |
|---|---|
| `mediterranean.db` → `hosts` / `known_hosts` | 主机（凭据仅存引用 key）、主机指纹 |
| `mediterranean.db` → `cloud_accounts` / `cloud_instances` / `cloud_costs` | 云账号（AK ID + 地域）、同步的实例、费用缓存（不含 secret） |
| `mediterranean.db` → `registry_sources` / `registry_service_instances` | 注册中心源（不含密码）、同步的服务实例 |
| `mediterranean.db` → `notification_channels` / `alert_rules` / `alerts` / `alert_cooldowns` | 通知渠道（不含密钥）、预警规则、预警历史（含投递结果）、冷却状态 |
| `vault.bin` | 加密凭据：`host:<id>:password|passphrase`、`cloud:<id>:secret`、`registry:<id>:password`、`notify:<id>:secret`；`nonce(24B) + XChaCha20-Poly1305` |
| `policy.toml` | 自定义策略规则 |

- **凭据加密**：主密钥 32 字节随机生成并由系统钥匙串托管；无钥匙串环境降级为 `master.key`。
- **主机密钥校验**：未知需确认后保存；变化硬错误且绝不覆盖。
- **安全拦截**：`App::exec_command` 是唯一程序化执行入口（CLI、GUI 快速执行、所有模块共用）。10 条 deny + 32 条 require_confirm 内置规则（含 `confirm-arthas`）+ `policy.toml` 自定义。规则基于「命令视图」匹配：原始命令、去引号/反斜杠转义、`${IFS}`/`$IFS` 展开、ANSI-C `$'\x..'` 解码、按 shell 分隔符拆分、无空格重定向分词、花括号展开、去空变量/参数展开/命令替换/反引号内容拼接视图、剥离 `sudo/env/nohup/timeout/nice/xargs/command/exec/unshare/nsenter/taskset/busybox` 等包装、递归展开 `sh -c`/`bash -lc`/`eval`/`su -c`/here-string、解包嵌套 `$(...)`、可执行路径取 basename；规则锚定简单命令位置（`echo "rm -rf /"` 等文本参数不再误杀）。

## 测试

- 单元测试（50 个）：
  - 策略引擎 12、主机密钥校验 3、ssh config 解析 4、模块相关 6、应用逻辑（云/注册中心/架构图/预警规则匹配）7
  - 云公共库 2、阿里云 4、华为云 3、腾讯云 4、Nacos 4、通知适配器 3（Webhook 签名与载荷、飞书签名、飞书体构造）
- 冒烟测试 `test/smoke_cli.py`：本地 paramiko SSH mock + 本地 HTTP 捕获服务器：
  - SSH/策略/凭据/主机导入/模块/云账号/注册中心/架构图（同 M1–M4）
  - **主机编辑与测试连接（v0.7.0）**：未保存参数测试（密码/私钥/错误密码/缺凭据）、编辑字段与密码、仅改非凭据字段保持原凭据、密码→私钥切换后旧密文清理、重名拒绝、编辑时复用已存凭据测试参数
  - **M5 预警**：渠道添加（secret 不泄露、vault 记录）、非法渠道类型、规则添加（未知渠道 `not_found`）、策略拒绝自动触发 `policy_denied` 并验证 Webhook 收到的签名头与载荷、规则测试预警首次发送 + 冷却期内第二次被抑制、飞书直发校验 `timestamp/sign` 签名公式、单渠道测试、渠道/规则删除后 vault 清理且历史保留。
- 策略暴力测试 `test/policy_bruteforce.py`（3662 条用例）：
  - 34 条 deny 基础命令（含公开资料中的空变量插入 `r$@m`、`r${u}m`、反引号/`$()` 拼接、花括号展开 `{rm,-rf,/}`、无空格重定向 `rm</dev/null -rf /`）× 44 种包装器、250 组随机双重包装、引号/部分引号/反斜杠/`${IFS}`/`$IFS`/ANSI-C `$'\x..'`/路径前缀/命令链混淆，全部必须 `deny`；
  - 41 条需确认命令（含 `${PATH:0:1}` 参数切片构造路径、`$0` 复用、`sed e` 执行、`find -exec/-execdir`、`tar --checkpoint-action`、glob 命令名、`source`/`.`、管道进 shell/解释器、命令替换等）× 包装/双重包装，全部不得 `allow`；
  - 65 条真实运维安全命令全部 `allow`（防误杀）；120 条随机垃圾输入不崩溃；
  - `--exec-host <主机>` 真机端到端：拒绝命令返回 `policy_denied`（退出码 4）且不建连执行，需确认命令非交互返回 `confirmation_required`（退出码 3）且标记文件未被删除，主机保持存活。
- 真机验证（M2 阶段）：WSL Ubuntu 24.04 + OpenSSH 9.6 上验证 SSH 与四个模块全流程。
- 真机验证（M2 阶段）：WSL Ubuntu 24.04 + OpenSSH 9.6 上验证 SSH 与四个模块全流程。

## 路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| M0 | 骨架、核心分层、SQLite、加密凭据库、主机密钥校验、策略引擎、SSH exec/终端、CLI + 自描述、Tauri 壳 + 终端 | ✅ |
| M1 | 导入 ~/.ssh/config、已知主机管理、多会话标签、GUI 快速执行、NSIS 安装包 + CLI sidecar | ✅（v0.2.0） |
| M2 | Shell 程序模块（系统概览、日志查看、文件下载、Arthas 助手）、模块自描述、桌面工具箱、WSL 真机验证 | ✅（v0.3.0） |
| M3 | 云平台对接：阿里云/华为云/腾讯云（实例、费用、凭据加密存储、自动关联主机、桌面云平台视图） | ✅（v0.4.0） |
| M4 | 注册中心 Nacos 对接（服务/实例同步、鉴权、主机关联）、统一架构图 API、桌面注册中心与架构视图 | ✅（v0.5.0） |
| M5 | 预警推送（通用 webhook、飞书机器人）、预警规则/冷却去重、自动触发、预警历史、桌面预警中心 | ✅（v0.6.0） |
| M5.1 | 主机编辑（CLI `host edit` + 桌面编辑表单）、表单内「测试连接」（未保存参数 / 复用已存凭据）、主机列表刷新；策略规则加固（命令视图归一化 + 包装/混淆/嵌套 shell 识别 + `find -delete/-exec`、解释器内联执行、动态 shell、下载后执行等确认规则）+ 暴力测试 | ✅（v0.7.0） |

**已知限制 / 后续可选方向**：
- 预警：飞书仅用文本消息（未用卡片）；无「静默时段/分级升级/重试队列」；冷却状态持久化在 SQLite，删除规则不会清理其冷却记录（无害）；规则当前仅支持新增/删除（暂不支持编辑，需删除后重建）。
- 云平台目前只覆盖计算实例与账号级费用汇总（不含 RDS/SLB/OSS 等产品实例）；仅支持 AK/SK 长期凭据；真实云 API 需用实际账号复核费用字段/华为 project_id 获取。
- 注册中心目前仅 Nacos v1 OpenAPI、每个源固定一个 namespace + group、未实测真实 Nacos 服务。
- 架构视图仅展示关联关系（归属/承载/注册/实例），**不含「流量」边**（数据源待确认：建议 v1 用主机 `ss`/`netstat` 采样或仅保留服务注册关系）。
- 文件传输走 SSH exec + base64（`russh-sftp` 版本不兼容）；日志查看为快照 tail；Shell 模块为 application 内置；暂不支持 ssh-agent。
- 策略引擎为静态 shell 归一层：能拆解引号/转义/变量空替换/花括号展开/命令替换拼接/包装器/嵌套 shell 等常见混淆；但无法静态还原脚本文件内容、运行时变量拼接（`a=rm; $a -rf /` 由 `confirm-dynamic-command` 人工确认）、任意命令替换输出（`confirm-command-substitution` 人工确认）、解释器内联代码/动态 shell/管道进 shell 或解释器（人工确认）、`sed e`/`tar` 外部命令钩子（人工确认）。

## 许可证

[MIT](LICENSE)


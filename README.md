# Mediterranean

跨平台桌面运维工作台（Rust 核心 + Tauri 2 GUI + CLI），面向不太熟悉 Linux 的后端/新手程序员做可视化日常运维；**自身不集成 AI**，只提供 `CLI + JSON + 自描述文件` 让 AI 灵活调用，所有程序化执行统一经过安全策略拦截。

- 当前版本：**v0.7.0**（持续迭代）：统一左侧实例栏与无遮罩可拖动弹窗、云平台与主机资产合并、工作台主机拖拽多选与批量编辑、注册配置中心左右分栏服务筛选、架构视图纵向单页重排（SSH 状态标签、悬浮详情/筛选/缩放/概览）、全局消息中心与运行时指标/流量采集；M0–M5 路线图全部完成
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
│  ├─ domain/                 # 领域模型（Host / KnownHost / Cloud* / Registry* / PolicyRule / TopologyGraph / DomainEvent）
│  ├─ ports/                  # 端口 trait 契约（仓储、凭据、策略、传输、确认、事件总线、CloudProvider/CloudStore、RegistryProvider/RegistryStore、AlertStore/Notifier）
│  ├─ application/            # 用例编排层 App（不依赖具体 adapter）
│  │  ├─ architecture/        # 架构图与运行时：mod.rs 用例入口 / graph.rs 拓扑构建 / config_edges.rs Nacos 配置引用推导 / runtime.rs 指标与 SSH 流量采集
│  │  ├─ modules/             # 内置只读/受限 Shell 模块（system-overview / log-view / files / arthas / runtime-snapshot）
│  │  └─ *.rs                 # hosts / cloud / registry / alert / exec / import / known_hosts / ssh_config / verifier 等用例
│  ├─ adapter-store/          # SQLite 适配器（sqlx）：hosts、known_hosts、cloud_accounts/instances/resources/costs、registry、alerts
│  ├─ adapter-vault/          # 加密凭据库：系统钥匙串 + XChaCha20-Poly1305
│  ├─ adapter-policy/         # 声明式策略引擎（内置高危规则 + policy.toml 自定义规则 + 命令视图归一化）
│  ├─ adapter-ssh/            # russh SSH 传输：exec / 交互 shell(PTY) / 主机密钥回调
│  ├─ adapter-cloud-common/   # 云适配器公共库：HTTP 客户端、RFC3986 编码、HMAC/SHA 工具
│  ├─ adapter-cloud-aliyun/   # 阿里云：RPC HMAC-SHA1 签名，ECS 实例 + BSS 账单
│  ├─ adapter-cloud-huawei/   # 华为云：SDK-HMAC-SHA256 签名，ECS/扩展资源 + BSS 费用
│  ├─ adapter-cloud-tencent/  # 腾讯云：TC3-HMAC-SHA256 签名，CVM 实例 + Billing 汇总
│  ├─ adapter-registry-nacos/ # Nacos v1 OpenAPI：登录鉴权、服务/实例/配置分页、健康检查
│  ├─ adapter-notify/         # 通知适配器：通用 webhook（HMAC 签名）、飞书机器人（签名校验）
│  ├─ bootstrap/              # 组合根：装配各 adapter、云/Nacos provider 与通知 notifier
│  └─ cli/                    # CLI 入口 `mediterranean` + 自描述 manifest 生成
├─ desktop/
│  ├─ src/
│  │  ├─ App.tsx              # 应用外壳：顶栏导航、工作台编排、全局消息中心 Provider/Rail、自绘窗口控制
│  │  ├─ Sidebar.tsx          # 共享左侧栏/右键菜单/拖宽 hook/无遮罩可拖动 Modal
│  │  ├─ MessageCenter.tsx    # 消息中心兼容门面（re-export message-center 模块）
│  │  ├─ message-center/      # 独立消息中心模块：types / constants / icons / context(Provider/Toast) / MessageCenterUI
│  │  ├─ ArchitectureView.tsx # 架构页容器：数据加载、筛选、缩放、画布编排
│  │  ├─ architecture/        # 架构视图模块：types / constants / icons / ui / layout / edgeRouting / NodeCard / DetailPanel / Minimap / ViewOverlays
│  │  ├─ CloudView.tsx + cloud/        # 云平台/主机资产合并页 + 云账号弹窗表单 + 数据模型/helper
│  │  ├─ RegistryView.tsx + registry/  # 注册配置中心页 + Nacos 连接弹窗表单 + 数据模型/helper
│  │  ├─ AlertsView.tsx       # 预警中心（渠道/规则/历史/测试）
│  │  ├─ Toolbox.tsx          # 工作台工具箱（系统概览/日志/文件/Arthas）
│  │  ├─ CodeBlock.tsx        # 代码高亮与终端转录格式化
│  │  ├─ workspace/           # 主机表单、批量编辑表单、SSH 终端会话、工作台类型
│  │  ├─ shell/               # 无边框窗口的最小化/最大化/关闭控制
│  │  └─ lib/                 # 跨页面共享 format 与 ui 样式常量
│  ├─ src-tauri/              # Tauri 2 后端：IPC 命令、会话管理、确认弹窗桥接、打包配置
│  └─ dist/                   # 前端构建产物（内嵌进 release 可执行文件）
├─ bin/                       # 桌面端独立可执行文件（按版本命名）+ 图标
├─ manifest/                  # 生成的自描述文件（commands + modules）
├─ docs/architecture.md       # 架构、安全模型、前端模块结构、扩展点、路线图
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
| `runtime-snapshot` | 只读运行时快照（约 1 秒采样）：CPU/内存/磁盘 IO/网络速率、TCP 连接句柄、每条 established 连接的进程与字节速率（供架构图实时指标/流量使用） | low | 无 |

模块执行全部走 `App::exec_command` 策略门；`arthas action=command` 命中内置 `confirm-arthas` 规则需人工确认（CLI 非交互 → 退出码 3；GUI → 弹窗）。

### 云平台（M3）

```bash
# 添加账号（secret 仅存加密凭据库；列表/输出绝不返回 secret）
$M --json cloud account add --name ali-prod --provider aliyun \
   --access-key-id LTAI... --secret-access-key '***' --regions cn-hangzhou,cn-shanghai
$M --json cloud account add --name hw-prod --provider huawei --access-key-id HW... --secret-access-key '***'
$M --json cloud account add --name tc-prod --provider tencent --access-key-id TC... --secret-access-key '***'
$M --json cloud account edit ali-prod --name ali-prod --regions cn-hangzhou   # 省略 secret 保留原密文
$M --json cloud account list
$M --json cloud account test ali-prod                                        # 已保存账号测试连接
$M --json cloud account test --provider huawei --access-key-id HW... --secret-access-key '***'  # 未保存参数测试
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
# 添加 Nacos 连接（一个源 = 一个连接，不需要指定命名空间/分组；地址可带 /nacos 后缀；密码仅存加密凭据库）
$M --json registry source add --name nacos-dev --provider nacos \
   --server-url http://127.0.0.1:8848 \
   --username nacos --password '***'          # 无鉴权则省略 username/password
$M --json registry source edit nacos-dev --server-url http://127.0.0.1:8848   # 省略密码保留原密文；--username "" 清空鉴权
$M --json registry source list
$M --json registry source test nacos-dev       # 已保存连接测试
$M --json registry source test --server-url http://127.0.0.1:8848   # 未保存参数测试
$M --json registry source remove nacos-dev

$M --json registry sync --source nacos-dev    # 同步该连接下全部命名空间/分组的服务与实例（不指定则同步全部源）
$M --json registry services --source nacos-dev      # 服务列表 + 健康/总数
$M --json registry instances --source nacos-dev     # 实例列表 + 关联主机
$M --json registry configs --source nacos-dev --namespace xchd_prod  # 配置列表（含内容）

$M --json architecture graph                  # 统一架构拓扑图（nodes + edges）
$M --json architecture runtime                # 实时指标（云监控 + SSH 快照）与实例间/中间件流量
```

| 项 | 说明 |
|---|---|
| 注册中心协议 | Nacos v1 OpenAPI：`POST /nacos/v1/auth/login`（可选，表单 username/password 取 accessToken）；`GET /nacos/v1/console/namespaces`（自动发现全部命名空间，端点不可用时退回 public）；`GET /nacos/v1/ns/catalog/services`（分页列服务，不按 group 过滤）；`GET /nacos/v1/ns/instance/list`（逐服务取实例，兼容 v1 顶层 `hosts` 与 v2 `data.hosts`）；`GET /nacos/v1/cs/configs`（按命名空间分页拉取配置元数据与内容，缺内容时逐项拉详情） |
| 源配置 | 一个源 = 一个连接：server_url + 可选用户名/密码；**不指定命名空间与分组**，同步时自动遍历全部命名空间/分组与配置；`server_url` 自动去尾 `/` 与 `/nacos` |
| 实例模型 | `registry_id/namespace/group/service/ip/port/healthy/enabled/weight/cluster/metadata/fetched_at` |
| 配置模型 | `registry_id/namespace/group/data_id/config_type/app_name/description/content/md5/fetched_at` |
| 自动关联 | 服务实例 IP == 主机地址（`link_reason=ip`）→ 输出 `linked_host_id/linked_host_name` |
| 架构图节点 | 云资源节点（`cloud_instance/cloud_evs/cloud_eip/cloud_bandwidth/cloud_elb/cloud_listener/cloud_certificate/cloud_vpc/cloud_subnet/cloud_security_group/cloud_hss_host/cloud_rds/cloud_dcs/cloud_dcs_node/cloud_rocketmq/cloud_smn_topic/cloud_obs_bucket/cloud_kms_key/cloud_keypair`，按云账号属性筛选，不生成 `cloud_account` 节点）+ `host / registry / service / service_instance` |
| 架构图边 | 云实例→主机 `hosted_on`（label 为 public_ip/private_ip/name）；EIP 绑定 `bound_to`；ELB 后端池成员（`GET /v3/{project_id}/elb/pools` + `/pools/{id}/members`）→ 云实例 `forwards_to`（label 为监听协议端口→后端端口）；Nacos 配置引用：按 Data ID 关联服务/ECS，匹配 RDS/DCS/RocketMQ 的 IP/域名/解析主机名生成 ECS→中间件 `uses_middleware`（label 为 `config:<dataId>`，共享 `application-*.yml` 仅应用于没有专属配置的服务）；云资源关系 `attached_to / encrypted_by / uses_bandwidth / in_vpc / in_subnet / uses_security_group / protects / has_listener / uses_cert / node_of`；注册中心 `registered_in / instance_of / runs_on`（`runs_on` 同时连接服务实例→匹配私网/公网 IP 的云实例与主机）；实时流量支持任意两端（含中间件之间）画流量线 |
| 运行时指标 | 华为云 Cloud Eye（`POST /V1.0/{project_id}/batch-query-metric-data`）：SYS.ECS `cpu_util / network_vm_connections / disk_read_bytes_rate / disk_write_bytes_rate / network_incoming_bytes_aggregate_rate / network_outgoing_bytes_aggregate_rate` + AGT.ECS `mem_usedPercent`；主机侧 `runtime-snapshot` 模块采集 CPU/内存/IO/连接/网络 |
| 实时流量 | 对可 SSH 主机采样两次 `ss -Htinp state established`（约 1 秒）计算每条连接的字节速率，按对端 IP:端口 映射到：Nacos 服务实例所在的云实例/主机（`service_call`，实例↔实例）或 RDS/DCS/RocketMQ/ELB 端点（`tool_traffic`，实例→中间件）；仅保留双端均被采样的连接一次，避免重复 |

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

## 桌面端（M1 + M2 + M3 + M4 + M5 + 持续增强）

- 顶栏：**工作台**、**云平台**、**注册配置中心**、**架构**、**预警**；无边框窗口自绘最小化/最大化/关闭按钮、拖拽标题栏与双击最大化；最左侧固定窄栏为全局消息中心入口（图形化铃铛图标 + 未读角标）。
- **统一左侧栏与弹窗**（`Sidebar.tsx`）：主机 / 云账号 / 注册中心共用可拖动调宽并记忆宽度（`localStorage`）、右键菜单编辑/测试连接/移除；新增与编辑统一改为无遮罩、可拖动标题栏的 `Modal` 弹窗，保留「测试连接」（未保存参数验证；编辑时留空凭据复用已存凭据）。
- **工作台**：
  - 主机侧边栏支持左键按住上下拖拽连续多选（拖到列表边缘自动滚动），多选后右键「批量编辑主机（N 台）」，除名称与 IP 外可批量修改端口/用户名/密码/私钥路径/口令/标签；值一致时预填，不一致留空保持不变；
  - 会话标签栏右侧固定「已知主机」「策略规则」入口；多会话标签 + xterm.js 终端 + 快速执行（策略门 + 确认弹窗）+ 工具箱（系统概览/日志/文件下载/Arthas）；
  - 云同步自动创建主机（`managed_by=cloud`，`auth.type=none`，不可删除，可编辑补充凭据）。
- **云平台 / 主机资产合并页（M3+）**：
  - 左侧云账号列表（阿里云/华为云/腾讯云，AK/SK 加密存储；支持「全部云账号」跨账号汇总、右键编辑/测试连接/移除，弹窗表单）；
  - 资产类型标签：ECS、云硬盘 EVS、EIP、ELB、监听器、SSL 证书、HSS、RDS、Redis 实例/节点、RocketMQ、SMN、OBS、VPC、子网、安全组等，点击标签切换独立资源表；
  - ECS 表合并云/账号/状态/区域/公网私网 IP/规格/关联主机/EVS·EIP·HSS 统计，点击行右侧悬浮/侧栏显示挂载 EVS、EIP、HSS 详情；资源行点击显示完整字段；
  - 费用账期查询与「同步实例 + 费用」；同步/查询/测试/错误等事件统一写入全局消息中心。
- **注册配置中心（M4+）**：
  - Nacos 连接侧边栏：一个条目 = 一个连接（自动发现全部命名空间与分组），弹窗添加/编辑，右键测试连接/移除；
  - 「服务与实例」页左右分栏：左侧多行卡片式服务列表（顶部「全部」），点击服务只显示该服务实例，右侧实例表（命名空间/服务/分组/地址/健康/启用/集群/关联主机）；
  - 「配置管理」页：Data ID/分组/类型/大小/应用描述/采集时间与搜索，展开内容按 yaml/json/properties/xml 着色；同步覆盖服务、实例、配置。
- **架构视图（M4+）**：
  - 单页纵向流向布局：`公网入口`（证书/EIP/未绑定监听器标签 + 统一宽高均匀排布的 ELB 卡片）→ 主 `VPC / 子网 / ECS`（5 列网格）→ 同子网内 `公共服务 / 中间件`（按连接关系对齐列）→ `注册配置中心` → `其他 VPC` → `存储与安全`；区域容器包住内部层级，其他区域按元素数量从多到少向下排列；KMS 密钥、SSH 密钥对与运维主机卡片不在画布中展示；
  - 连线采用正交通道/行间空隙与列间纵向通道，避免穿过卡片；支持 `ELB→ECS` 转发、`ECS→中间件` 配置引用、`实例↔实例`/`实例→中间件` 实时流量动画与选中高亮；
  - ECS 卡片融合 EIP/带宽、EVS、HSS、Nacos 服务与指标，状态标签左侧为 **SSH 状态标签**（绿=已连通、红=已关联但未连通、灰=未关联），点击查看仅 SSH 可获取的服务器内部信息（`/proc` CPU/内存用量、`ss` 连接句柄、磁盘 IO、网络吞吐）；
  - 交互：单页滚动 + 自动适配宽度（窗口/全屏变化自适应），`Ctrl+滚轮`缩放（放大以鼠标焦点为中心，缩小保持居中），左下角半透明缩放/全屏悬浮条；右上角默认折叠的半透明「图例与筛选」悬浮窗（账号/类型/连线图例）；右下角半透明可折叠、可拖拽定位的概览图；右侧节点详情为悬浮卡片，不挤占页面主体、不触发重排；
  - 运行时采集提示/失败不再内联展示，统一进入消息中心并弹出气泡。
- **消息中心（独立模块 `message-center/`）**：
  - 全局单例 Provider；页面通过 `useMessageNotifier()` 的 `notify(input)` 发出消息，严格遵循 `NotifyInput/AppMessage` 定义：`level`（info/success/warning/error）、`title`、`summary`（气泡概要）、`content`（完整内容）、`page/pageId`（来源页面可跳转）、`key`（同 key 原地去重更新）、`actions`（交互动作）、`muteable`、`autoDismissMs`；
  - 支持纯提示/交互消息、已读未读（点击/全部已读/清除已读/未读与交互筛选）、等级与时间展示、气泡弹出（按等级自动消失，错误常驻）、交互动作执行与错误回报、**本次使用不再提示**（按 key 写入 sessionStorage，本次运行静默并标记已读，重开应用恢复）；
  - 入口为最左侧窄栏图形化铃铛 + 未读角标，点击打开悬浮消息中心面板；工作台/云平台/注册配置中心/架构/预警均已迁移到该模块。
- **预警中心（M5）**：
  - 通知渠道（Webhook/飞书、测试、删除）、预警规则（事件/渠道、冷却、启用）、最近 100 条预警历史与测试发送；操作结果统一进入消息中心。
## 数据目录与安全模型

默认数据目录（`--data-dir` 可覆盖）：`%APPDATA%\Mediterranean\Mediterranean\data`（macOS/Linux 为系统应用数据目录）。

| 文件 / 表 | 说明 |
|---|---|
| `mediterranean.db` → `hosts` / `known_hosts` | 主机（凭据仅存引用 key；含 `managed_by/cloud_account_id/cloud_provider/cloud_instance_id` 云同步自动主机字段，启动时自动迁移旧库）、主机指纹 |
| `mediterranean.db` → `cloud_accounts` / `cloud_instances` / `cloud_resources` / `cloud_costs` | 云账号（AK ID + 地域）、同步的实例、扩展资源（磁盘/网络/安全/数据库等）、费用缓存（不含 secret） |
| `mediterranean.db` → `registry_sources` / `registry_service_instances` / `registry_configs` | 注册配置中心连接（不含密码；旧 namespace/group_name 列保留兼容但不再使用）、同步的服务实例（含实际 namespace/group）、同步的配置（含内容） |
| `mediterranean.db` → `notification_channels` / `alert_rules` / `alerts` / `alert_cooldowns` | 通知渠道（不含密钥）、预警规则、预警历史（含投递结果）、冷却状态 |
| `vault.bin` | 加密凭据：`host:<id>:password|passphrase`、`cloud:<id>:secret`、`registry:<id>:password`、`notify:<id>:secret`；`nonce(24B) + XChaCha20-Poly1305`；自动创建的主机初始 `auth.type=none`，补充凭据后才写入 vault |
| `policy.toml` | 自定义策略规则 |

- **凭据加密**：主密钥 32 字节随机生成并由系统钥匙串托管；无钥匙串环境降级为 `master.key`。
- **主机密钥校验**：未知需确认后保存；变化硬错误且绝不覆盖。
- **安全拦截**：`App::exec_command` 是唯一程序化执行入口（CLI、GUI 快速执行、所有模块共用）。10 条 deny + 32 条 require_confirm 内置规则（含 `confirm-arthas`）+ `policy.toml` 自定义。规则基于「命令视图」匹配：原始命令、去引号/反斜杠转义、`${IFS}`/`$IFS` 展开、ANSI-C `$'\x..'` 解码、按 shell 分隔符拆分、无空格重定向分词、花括号展开、去空变量/参数展开/命令替换/反引号内容拼接视图、剥离 `sudo/env/nohup/timeout/nice/xargs/command/exec/unshare/nsenter/taskset/busybox` 等包装、递归展开 `sh -c`/`bash -lc`/`eval`/`su -c`/here-string、解包嵌套 `$(...)`、可执行路径取 basename；规则锚定简单命令位置（`echo "rm -rf /"` 等文本参数不再误杀）。

## 测试

- 单元测试（`cargo test --workspace`，当前 59 个通过）：
  - 策略引擎 12、应用逻辑 23（架构图/配置引用/运行时索引/主机密钥校验/云/注册中心/模块/预警规则）、云公共库 2、阿里云 4、华为云 6、腾讯云 4、Nacos 5、通知适配器 3
- 冒烟测试 `test/smoke_cli.py`：本地 paramiko SSH mock + 本地 HTTP 捕获服务器：
  - SSH/策略/凭据/主机导入/模块/云账号/注册中心/架构图（同 M1–M4）
  - 主机编辑与测试连接：未保存参数测试（密码/私钥/错误密码/缺凭据）、编辑字段与密码、仅改非凭据字段保持原凭据、密码→私钥切换后旧密文清理、重名拒绝、编辑时复用已存凭据测试参数
  - M5 预警：渠道添加（secret 不泄露、vault 记录）、非法渠道类型、规则添加（未知渠道 `not_found`）、策略拒绝自动触发 `policy_denied` 并验证 Webhook 签名头与载荷、规则测试预警首次发送 + 冷却期内第二次被抑制、飞书直发校验 `timestamp/sign` 签名公式、单渠道测试、渠道/规则删除后 vault 清理且历史保留。
- 策略暴力测试 `test/policy_bruteforce.py`（3662 条用例）：覆盖 deny 命令 × 44 种包装器、随机双重包装、引号/转义/`${IFS}`/ANSI-C/花括号/无空格重定向/命令替换/嵌套 shell 混淆；require_confirm 命令不得被 allow；真实运维安全命令不得误杀；随机垃圾输入不崩溃；支持 `--exec-host` 真机端到端验证。
- 真机验证（M2 阶段）：WSL Ubuntu 24.04 + OpenSSH 9.6 上验证 SSH 与模块全流程。
- 前端构建：`cd desktop && pnpm build`（`tsc --noEmit && vite build`）。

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
- 云平台：已同步多种扩展资源（EVS/EIP/ELB/监听器/证书/HSS/RDS/DCS/RocketMQ/SMN/OBS/KMS/VPC/子网/安全组），但真实云 API 需用实际账号复核费用字段/华为 project_id 获取；仅支持 AK/SK 长期凭据。
- 注册中心：仅 Nacos v1 OpenAPI（自动遍历命名空间/分组/配置）；真实 Nacos 鉴权/版本差异需用实际实例复核；Consul/Eureka/K8s 未接入。
- 架构视图：单页纵向流向（非无限画布）；KMS 密钥、SSH 密钥对与运维主机卡片不单独展示，SSH 状态与内部信息通过 ECS 卡片标签进入；云监控指标目前仅华为云 Cloud Eye 接入，其余云厂商依赖主机 SSH 快照。
- 消息中心：消息列表保存于当前运行内存，静默 key 存于 sessionStorage（仅本次运行有效）；暂不持久化历史消息。
- 文件传输走 SSH exec + base64（`russh-sftp` 版本不兼容）；日志查看为快照 tail；Shell 模块为 application 内置；暂不支持 ssh-agent。
- 策略引擎为静态 shell 归一层：能拆解引号/转义/变量空替换/花括号展开/命令替换拼接/包装器/嵌套 shell 等常见混淆；但无法静态还原脚本文件内容、运行时变量拼接（`a=rm; $a -rf /` 由 `confirm-dynamic-command` 人工确认）、任意命令替换输出（`confirm-command-substitution` 人工确认）、解释器内联代码/动态 shell/管道进 shell 或解释器（人工确认）、`sed e`/`tar` 外部命令钩子（人工确认）。

## 许可证

[MIT](LICENSE)


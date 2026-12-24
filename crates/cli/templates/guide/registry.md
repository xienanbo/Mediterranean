# 注册配置中心（registry）

当前支持 Nacos。密码加密保存在 vault。

## 数据源
- `registry source list`
- `registry source add --name <名> [--provider nacos] --server-url <http://host:8848> [--username <用户> --password-stdin]`（URL 末尾的 `/nacos` 会被去掉）
- `registry source edit <名或ID> [--name ...] [--provider ...] [--server-url ...] [--username ...] [--password-stdin]`（省略 password 保持原密码；`--username ""` 清除认证和已存密码）
- `registry source remove <名或ID>`（同时删除已同步数据和密码）
- `registry source test [<名或ID>] [--provider ... --server-url ... --username ... --password-stdin]`

## 同步与查询
- `registry sync [--source <名或ID>]`：同步服务、实例、配置及命名空间，并自动按 IP 关联主机。
- `registry services [--source <名或ID>]`：服务及健康实例数。
- `registry instances [--source <名或ID>]`：实例列表及关联主机。
- `registry configs [--source <名或ID>] [--namespace <命名空间>]`：配置项元数据与内容。
- `registry source test` / `registry sync` 会访问外部注册中心。

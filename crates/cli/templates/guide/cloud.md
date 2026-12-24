# 云平台（cloud）

支持阿里云、华为云、腾讯云。密钥加密保存在 vault，所有调用不需要也不应传密钥（新增账号时用标准输入传 secret）。

## 账号
- `cloud account list`
- `cloud account add --name <名> --provider aliyun|huawei|tencent --access-key-id <AK> --secret-access-key-stdin [--regions cn-hangzhou,cn-shanghai]`
- `cloud account edit <名或ID> [--name ...] [--provider ...] [--access-key-id ...] [--secret-access-key-stdin] [--regions ...]`（省略 secret 表示保持原密钥）
- `cloud account remove <名或ID>`（同时删除已同步实例/成本与密钥）
- `cloud account test [<名或ID>] [--provider ... --access-key-id ... --secret-access-key-stdin --regions ...]`

兼容参数 `--secret-access-key <明文>` 仍可用但不推荐（会暴露在命令行）。

## 同步与查询
- `cloud sync [--account <名或ID>] [--period YYYY-MM]`：调用云 API 同步实例（带 `--period` 时同时拉取该月成本）；按公网/私网 IP 自动关联主机，并为每个实例生成一个托管主机（`managed_by=cloud`，不能手动删除）。
- `cloud instances [--account <名或ID>]`：已同步实例及关联主机。
- `cloud cost --account <名或ID> --period YYYY-MM [--refresh]`：查询成本（缓存结果，`--refresh` 强制重新拉取）。
- `cloud account test` / `sync` / `cost --refresh` 会调用外部云 API（见 manifest 的 `calls_external_api`）。

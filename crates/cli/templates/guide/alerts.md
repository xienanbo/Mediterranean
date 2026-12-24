# 告警与通知（alerts）

## 通知渠道
- `alert channel list`
- `alert channel add --name <名> --kind webhook|feishu --url <URL> [--secret-stdin]`（签名密钥加密保存）
- `alert channel remove <名或ID>`

## 告警规则
- `alert rule list`
- `alert rule add --name <名> [--event-types policy_denied,host_key_error,host_connection_failed,cloud_instances_changed,registry_health_changed,test] [--channels 渠道名或ID,...] [--cooldown 秒] [--disabled]`（事件类型或渠道留空表示全部）
- `alert rule remove <名或ID>`

## 测试与历史
- `alert test [--channel <名或ID>] [--message <文本>]`：按规则触发测试告警，或直接测试某个渠道；受冷却时间抑制。
- `alert history [--limit N]`：告警历史与各渠道投递结果（默认 100，最大 1000）。

## 说明
- 执行被策略拒绝（`policy_denied`）时会自动触发匹配规则的告警。
- 通知渠道密钥不会出现在任何输出或历史里（只显示 `has_secret`）。
- `alert test` 会真实发送外部通知（webhook / 飞书）。

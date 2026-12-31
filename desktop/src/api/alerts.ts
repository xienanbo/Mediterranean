import { invoke } from "@tauri-apps/api/core";
import type { AlertRecord, AlertRule, AlertTriggerResult, NotificationChannel } from "./types";

export interface NotificationChannelInput {
  name: string;
  kind: string;
  url: string;
  secret: string | null;
}

export interface AlertRuleInput {
  name: string;
  eventTypes: string[];
  channelIds: string[];
  cooldownSeconds: number;
  enabled: boolean;
}

export function listNotificationChannels(): Promise<NotificationChannel[]> {
  return invoke<NotificationChannel[]>("list_notification_channels");
}

export function addNotificationChannel(
  input: NotificationChannelInput,
): Promise<NotificationChannel> {
  return invoke<NotificationChannel>("add_notification_channel", { ...input });
}

export function removeNotificationChannel(channelRef: string): Promise<void> {
  return invoke("remove_notification_channel", { channelRef });
}

export function testNotificationChannel(
  channelRef: string,
  message: string | null,
): Promise<AlertRecord> {
  return invoke<AlertRecord>("test_notification_channel", { channelRef, message });
}

export function listAlertRules(): Promise<AlertRule[]> {
  return invoke<AlertRule[]>("list_alert_rules");
}

export function addAlertRule(input: AlertRuleInput): Promise<AlertRule> {
  return invoke<AlertRule>("add_alert_rule", { ...input });
}

export function removeAlertRule(ruleRef: string): Promise<void> {
  return invoke("remove_alert_rule", { ruleRef });
}

export function listAlerts(limit = 100): Promise<AlertRecord[]> {
  return invoke<AlertRecord[]>("list_alerts", { limit });
}

export function sendTestAlert(message: string | null): Promise<AlertTriggerResult> {
  return invoke<AlertTriggerResult>("send_test_alert", { message });
}

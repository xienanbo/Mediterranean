use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{Duration, Utc};
use domain::{
    AlertDelivery, AlertRecord, AlertRule, DomainEvent, NOTIFY_KINDS, NotificationChannel,
};
use ports::{NotificationMessage, Notifier};
use serde::Serialize;
use uuid::Uuid;

use crate::{App, AppError};

#[derive(Debug, Clone)]
pub struct NewChannel {
    pub name: String,
    pub kind: String,
    pub url: String,
    pub secret: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewAlertRule {
    pub name: String,
    pub event_types: Vec<String>,
    pub channel_ids: Vec<String>,
    pub cooldown_seconds: Option<u64>,
    pub enabled: Option<bool>,
}

/// An alertable event before rule matching.
#[derive(Debug, Clone)]
pub struct AlertEvent {
    pub event_type: String,
    pub severity: String,
    pub title: String,
    pub message: String,
    pub dedup_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlertTriggerResult {
    pub event_type: String,
    pub matched_rules: usize,
    pub suppressed: usize,
    pub alerts: Vec<AlertRecord>,
}

pub(crate) fn event_matches_rule(rule: &AlertRule, event_type: &str) -> bool {
    if !rule.enabled {
        return false;
    }
    rule.event_types.is_empty()
        || rule
            .event_types
            .iter()
            .any(|t| t == "*" || t.eq_ignore_ascii_case(event_type))
}

fn channel_secret_ref(channel_id: &str) -> String {
    format!("notify:{channel_id}:secret")
}

impl App {
    fn notifier(&self, kind: &str) -> Option<Arc<dyn Notifier>> {
        self.notifiers.iter().find(|n| n.kind() == kind).cloned()
    }

    pub async fn add_notification_channel(
        &self,
        input: NewChannel,
    ) -> Result<NotificationChannel, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "channel name must not be empty".into(),
            ));
        }
        let kind = input.kind.trim().to_lowercase();
        if !NOTIFY_KINDS.contains(&kind.as_str()) || self.notifier(&kind).is_none() {
            return Err(AppError::InvalidInput(format!(
                "unsupported channel kind '{kind}' (expected one of: {})",
                NOTIFY_KINDS.join(", ")
            )));
        }
        let url = input.url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(AppError::InvalidInput(
                "channel url must start with http:// or https://".into(),
            ));
        }
        if self.alert_store.find_channel_by_name(&name).await?.is_some() {
            return Err(AppError::InvalidInput(format!(
                "channel name already exists: {name}"
            )));
        }
        let secret = input.secret.filter(|s| !s.is_empty());
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let channel = NotificationChannel {
            id: id.clone(),
            name,
            kind,
            url,
            has_secret: secret.is_some(),
            created_at: now,
            updated_at: now,
        };
        if let Some(secret) = secret {
            self.vault.set(&channel_secret_ref(&id), &secret).await?;
        }
        self.alert_store.save_channel(&channel).await?;
        Ok(channel)
    }

    pub async fn list_notification_channels(&self) -> Result<Vec<NotificationChannel>, AppError> {
        Ok(self.alert_store.list_channels().await?)
    }

    pub async fn resolve_notification_channel(
        &self,
        reference: &str,
    ) -> Result<NotificationChannel, AppError> {
        if let Some(channel) = self.alert_store.get_channel(reference).await? {
            return Ok(channel);
        }
        if let Some(channel) = self.alert_store.find_channel_by_name(reference).await? {
            return Ok(channel);
        }
        Err(AppError::NotFound(format!(
            "notification channel '{reference}'"
        )))
    }

    pub async fn remove_notification_channel(
        &self,
        reference: &str,
    ) -> Result<NotificationChannel, AppError> {
        let channel = self.resolve_notification_channel(reference).await?;
        self.alert_store.delete_channel(&channel.id).await?;
        let _ = self
            .vault
            .delete(&channel_secret_ref(&channel.id))
            .await;
        Ok(channel)
    }

    pub async fn add_alert_rule(&self, input: NewAlertRule) -> Result<AlertRule, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::InvalidInput(
                "rule name must not be empty".into(),
            ));
        }
        if self.alert_store.find_rule_by_name(&name).await?.is_some() {
            return Err(AppError::InvalidInput(format!(
                "alert rule name already exists: {name}"
            )));
        }
        let mut event_types: Vec<String> = Vec::new();
        for item in input.event_types {
            let normalized = item.trim().to_lowercase();
            if !normalized.is_empty() && !event_types.contains(&normalized) {
                event_types.push(normalized);
            }
        }
        let mut channel_ids: Vec<String> = Vec::new();
        for reference in input.channel_ids {
            let reference = reference.trim();
            if reference.is_empty() {
                continue;
            }
            let channel = self.resolve_notification_channel(reference).await?;
            if !channel_ids.contains(&channel.id) {
                channel_ids.push(channel.id);
            }
        }
        let cooldown_seconds = input.cooldown_seconds.unwrap_or(300);
        if cooldown_seconds > 604_800 {
            return Err(AppError::InvalidInput(
                "cooldown_seconds must not exceed 604800 (7 days)".into(),
            ));
        }
        let now = Utc::now();
        let rule = AlertRule {
            id: Uuid::new_v4().to_string(),
            name,
            event_types,
            channel_ids,
            cooldown_seconds,
            enabled: input.enabled.unwrap_or(true),
            created_at: now,
            updated_at: now,
        };
        self.alert_store.save_rule(&rule).await?;
        Ok(rule)
    }

    pub async fn list_alert_rules(&self) -> Result<Vec<AlertRule>, AppError> {
        Ok(self.alert_store.list_rules().await?)
    }

    pub async fn resolve_alert_rule(&self, reference: &str) -> Result<AlertRule, AppError> {
        if let Some(rule) = self.alert_store.get_rule(reference).await? {
            return Ok(rule);
        }
        if let Some(rule) = self.alert_store.find_rule_by_name(reference).await? {
            return Ok(rule);
        }
        Err(AppError::NotFound(format!("alert rule '{reference}'")))
    }

    pub async fn remove_alert_rule(&self, reference: &str) -> Result<AlertRule, AppError> {
        let rule = self.resolve_alert_rule(reference).await?;
        self.alert_store.delete_rule(&rule.id).await?;
        Ok(rule)
    }

    pub async fn list_alerts(&self, limit: Option<u32>) -> Result<Vec<AlertRecord>, AppError> {
        let limit = limit.unwrap_or(100).clamp(1, 1000) as usize;
        Ok(self.alert_store.list_alerts(limit).await?)
    }

    async fn deliver_to_channel(
        &self,
        channel: &NotificationChannel,
        message: &NotificationMessage,
    ) -> AlertDelivery {
        let notifier = match self.notifier(&channel.kind) {
            Some(notifier) => notifier,
            None => {
                return AlertDelivery {
                    channel_id: channel.id.clone(),
                    channel_name: channel.name.clone(),
                    kind: channel.kind.clone(),
                    ok: false,
                    error: Some(format!("unsupported channel kind '{}'", channel.kind)),
                };
            }
        };
        let secret = if channel.has_secret {
            match self.vault.get(&channel_secret_ref(&channel.id)).await {
                Ok(secret) => secret,
                Err(err) => {
                    return AlertDelivery {
                        channel_id: channel.id.clone(),
                        channel_name: channel.name.clone(),
                        kind: channel.kind.clone(),
                        ok: false,
                        error: Some(err.to_string()),
                    };
                }
            }
        } else {
            None
        };
        match notifier
            .send(&channel.url, secret.as_deref(), message)
            .await
        {
            Ok(()) => AlertDelivery {
                channel_id: channel.id.clone(),
                channel_name: channel.name.clone(),
                kind: channel.kind.clone(),
                ok: true,
                error: None,
            },
            Err(err) => AlertDelivery {
                channel_id: channel.id.clone(),
                channel_name: channel.name.clone(),
                kind: channel.kind.clone(),
                ok: false,
                error: Some(err.to_string()),
            },
        }
    }

    /// Evaluate rules for an event, apply per-(rule, dedup_key) cooldowns,
    /// deliver notifications, persist alert history and publish AlertRaised.
    pub async fn trigger_alert(
        &self,
        event: AlertEvent,
    ) -> Result<AlertTriggerResult, AppError> {
        let rules = self.alert_store.list_rules().await?;
        let channels = self.alert_store.list_channels().await?;
        let channel_map: BTreeMap<&str, &NotificationChannel> =
            channels.iter().map(|c| (c.id.as_str(), c)).collect();
        let now = Utc::now();
        let message = NotificationMessage {
            event_type: event.event_type.clone(),
            severity: event.severity.clone(),
            title: event.title.clone(),
            message: event.message.clone(),
            timestamp: now.to_rfc3339(),
        };

        let mut matched_rules = 0usize;
        let mut suppressed = 0usize;
        let mut alerts: Vec<AlertRecord> = Vec::new();

        for rule in &rules {
            if !event_matches_rule(rule, &event.event_type) {
                continue;
            }
            matched_rules += 1;
            if rule.cooldown_seconds > 0 {
                if let Some(last) = self
                    .alert_store
                    .get_cooldown(&rule.id, &event.dedup_key)
                    .await?
                {
                    let elapsed = now.signed_duration_since(last);
                    if elapsed < Duration::seconds(rule.cooldown_seconds as i64) {
                        suppressed += 1;
                        continue;
                    }
                }
            }
            let targets: Vec<NotificationChannel> = if rule.channel_ids.is_empty() {
                channels.clone()
            } else {
                rule.channel_ids
                    .iter()
                    .filter_map(|id| channel_map.get(id.as_str()).map(|c| (*c).clone()))
                    .collect()
            };
            let mut deliveries = Vec::new();
            for channel in &targets {
                deliveries.push(self.deliver_to_channel(channel, &message).await);
            }
            let record = AlertRecord {
                id: Uuid::new_v4().to_string(),
                rule_id: Some(rule.id.clone()),
                rule_name: Some(rule.name.clone()),
                event_type: event.event_type.clone(),
                severity: event.severity.clone(),
                title: event.title.clone(),
                message: event.message.clone(),
                dedup_key: event.dedup_key.clone(),
                deliveries,
                created_at: now,
            };
            self.alert_store.save_alert(&record).await?;
            if rule.cooldown_seconds > 0 {
                self.alert_store
                    .set_cooldown(&rule.id, &event.dedup_key, now)
                    .await?;
            }
            self.events.publish(DomainEvent::AlertRaised {
                source: event.event_type.clone(),
                message: format!("{}: {}", event.title, event.message),
            });
            alerts.push(record);
        }

        Ok(AlertTriggerResult {
            event_type: event.event_type,
            matched_rules,
            suppressed,
            alerts,
        })
    }

    /// Send a manual test alert through all matching rules (`event_type = test`,
    /// dedup_key = `manual_test`, so rule cooldowns apply).
    pub async fn send_test_alert(
        &self,
        message: Option<&str>,
    ) -> Result<AlertTriggerResult, AppError> {
        self.trigger_alert(AlertEvent {
            event_type: "test".to_string(),
            severity: "info".to_string(),
            title: "Mediterranean 测试预警".to_string(),
            message: message
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("这是一条来自 Mediterranean 的测试预警")
                .to_string(),
            dedup_key: "manual_test".to_string(),
        })
        .await
    }

    /// Send a test message directly to one channel (bypasses rules and cooldowns).
    pub async fn test_notification_channel(
        &self,
        channel_ref: &str,
        message: Option<&str>,
    ) -> Result<AlertRecord, AppError> {
        let channel = self.resolve_notification_channel(channel_ref).await?;
        let now = Utc::now();
        let notification = NotificationMessage {
            event_type: "test".to_string(),
            severity: "info".to_string(),
            title: format!("通道测试：{}", channel.name),
            message: message
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("这是一条来自 Mediterranean 的测试消息")
                .to_string(),
            timestamp: now.to_rfc3339(),
        };
        let delivery = self.deliver_to_channel(&channel, &notification).await;
        let record = AlertRecord {
            id: Uuid::new_v4().to_string(),
            rule_id: None,
            rule_name: None,
            event_type: "test".to_string(),
            severity: "info".to_string(),
            title: notification.title.clone(),
            message: notification.message.clone(),
            dedup_key: format!("channel_test:{}", channel.id),
            deliveries: vec![delivery],
            created_at: now,
        };
        self.alert_store.save_alert(&record).await?;
        self.events.publish(DomainEvent::AlertRaised {
            source: "test".to_string(),
            message: format!("{}: {}", record.title, record.message),
        });
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn rule(event_types: Vec<&str>, enabled: bool) -> AlertRule {
        let now = Utc::now();
        AlertRule {
            id: "r1".into(),
            name: "rule".into(),
            event_types: event_types.into_iter().map(str::to_string).collect(),
            channel_ids: vec![],
            cooldown_seconds: 60,
            enabled,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn rule_matching_handles_wildcards_and_disabled() {
        assert!(event_matches_rule(&rule(vec![], true), "policy_denied"));
        assert!(event_matches_rule(&rule(vec!["*"], true), "anything"));
        assert!(event_matches_rule(&rule(vec!["POLICY_DENIED"], true), "policy_denied"));
        assert!(!event_matches_rule(&rule(vec!["test"], true), "policy_denied"));
        assert!(!event_matches_rule(&rule(vec![], false), "policy_denied"));
    }
}

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use domain::{AlertRecord, AlertRule, NotificationChannel};

use crate::PortError;

#[derive(Debug, Clone)]
pub struct NotificationMessage {
    pub event_type: String,
    pub severity: String,
    pub title: String,
    pub message: String,
    pub timestamp: String,
}

/// Notification channel adapter (webhook, Feishu bot, future channels).
#[async_trait]
pub trait Notifier: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn send(
        &self,
        url: &str,
        secret: Option<&str>,
        message: &NotificationMessage,
    ) -> Result<(), PortError>;
}

#[async_trait]
pub trait AlertStore: Send + Sync {
    async fn list_channels(&self) -> Result<Vec<NotificationChannel>, PortError>;
    async fn get_channel(&self, id: &str) -> Result<Option<NotificationChannel>, PortError>;
    async fn find_channel_by_name(&self, name: &str) -> Result<Option<NotificationChannel>, PortError>;
    async fn save_channel(&self, channel: &NotificationChannel) -> Result<(), PortError>;
    async fn delete_channel(&self, id: &str) -> Result<bool, PortError>;

    async fn list_rules(&self) -> Result<Vec<AlertRule>, PortError>;
    async fn get_rule(&self, id: &str) -> Result<Option<AlertRule>, PortError>;
    async fn find_rule_by_name(&self, name: &str) -> Result<Option<AlertRule>, PortError>;
    async fn save_rule(&self, rule: &AlertRule) -> Result<(), PortError>;
    async fn delete_rule(&self, id: &str) -> Result<bool, PortError>;

    async fn save_alert(&self, alert: &AlertRecord) -> Result<(), PortError>;
    async fn list_alerts(&self, limit: usize) -> Result<Vec<AlertRecord>, PortError>;

    async fn get_cooldown(
        &self,
        rule_id: &str,
        dedup_key: &str,
    ) -> Result<Option<DateTime<Utc>>, PortError>;
    async fn set_cooldown(
        &self,
        rule_id: &str,
        dedup_key: &str,
        at: DateTime<Utc>,
    ) -> Result<(), PortError>;
}

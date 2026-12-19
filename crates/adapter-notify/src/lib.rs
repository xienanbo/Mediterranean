//! Notification adapters: generic webhook (HMAC-SHA256 signed) and Feishu bot
//! (optional signing secret).

use async_trait::async_trait;
use chrono::Utc;
use cloud_common::{base64_encode, hmac_sha256, http_client};
use ports::{NotificationMessage, Notifier, PortError};
use serde_json::{Value, json};

pub struct WebhookNotifier {
    client: reqwest::Client,
}

impl WebhookNotifier {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }
}

impl Default for WebhookNotifier {
    fn default() -> Self {
        Self::new()
    }
}

pub struct FeishuNotifier {
    client: reqwest::Client,
}

impl FeishuNotifier {
    pub fn new() -> Self {
        Self {
            client: http_client(),
        }
    }
}

impl Default for FeishuNotifier {
    fn default() -> Self {
        Self::new()
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}

pub fn build_webhook_body(message: &NotificationMessage) -> String {
    json!({
        "event_type": message.event_type,
        "severity": message.severity,
        "title": message.title,
        "message": message.message,
        "timestamp": message.timestamp,
    })
    .to_string()
}

/// `sha256=<hex>` HMAC-SHA256 of the raw request body keyed by the channel secret.
pub fn webhook_signature(secret: &str, body: &str) -> String {
    format!(
        "sha256={}",
        hex::encode(hmac_sha256(secret.as_bytes(), body.as_bytes()))
    )
}

/// Feishu custom bot signature:
/// `base64(hmac_sha256(key = "{timestamp}\n{secret}", msg = ""))`.
pub fn feishu_sign(timestamp: i64, secret: &str) -> String {
    let key = format!("{timestamp}\n{secret}");
    base64_encode(&hmac_sha256(key.as_bytes(), b""))
}

pub fn build_feishu_body(
    timestamp: i64,
    secret: Option<&str>,
    message: &NotificationMessage,
) -> Value {
    let text = format!(
        "[{}] {}\n{}\n事件: {} · 时间: {}",
        message.severity, message.title, message.message, message.event_type, message.timestamp
    );
    let mut body = json!({
        "msg_type": "text",
        "content": { "text": text }
    });
    if let Some(secret) = secret.filter(|s| !s.is_empty()) {
        body["timestamp"] = json!(timestamp.to_string());
        body["sign"] = json!(feishu_sign(timestamp, secret));
    }
    body
}

#[async_trait]
impl Notifier for WebhookNotifier {
    fn kind(&self) -> &'static str {
        "webhook"
    }

    async fn send(
        &self,
        url: &str,
        secret: Option<&str>,
        message: &NotificationMessage,
    ) -> Result<(), PortError> {
        let body = build_webhook_body(message);
        let mut request = self
            .client
            .post(url)
            .header("Content-Type", "application/json")
            .header("X-Mediterranean-Event", &message.event_type);
        if let Some(secret) = secret.filter(|s| !s.is_empty()) {
            request = request.header("X-Mediterranean-Signature", webhook_signature(secret, &body));
        }
        let response = request
            .body(body)
            .send()
            .await
            .map_err(|e| PortError::Notify(format!("webhook request failed: {e}")))?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(PortError::Notify(format!(
                "webhook HTTP {status}: {}",
                truncate(&text, 200)
            )));
        }
        Ok(())
    }
}

#[async_trait]
impl Notifier for FeishuNotifier {
    fn kind(&self) -> &'static str {
        "feishu"
    }

    async fn send(
        &self,
        url: &str,
        secret: Option<&str>,
        message: &NotificationMessage,
    ) -> Result<(), PortError> {
        let timestamp = Utc::now().timestamp();
        let body = build_feishu_body(timestamp, secret, message);
        let response = self
            .client
            .post(url)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| PortError::Notify(format!("feishu request failed: {e}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|e| PortError::Notify(format!("feishu read body failed: {e}")))?;
        if !status.is_success() {
            return Err(PortError::Notify(format!(
                "feishu HTTP {status}: {}",
                truncate(&text, 200)
            )));
        }
        if let Ok(json) = serde_json::from_str::<Value>(&text) {
            let code = json
                .get("code")
                .and_then(|v| v.as_i64())
                .or_else(|| json.get("StatusCode").and_then(|v| v.as_i64()))
                .unwrap_or(0);
            if code != 0 {
                let msg = json
                    .get("msg")
                    .or_else(|| json.get("StatusMessage"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                return Err(PortError::Notify(format!(
                    "feishu API error {code}: {msg}"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloud_common::hmac_sha256;

    fn sample_message() -> NotificationMessage {
        NotificationMessage {
            event_type: "policy_denied".into(),
            severity: "warning".into(),
            title: "策略拦截".into(),
            message: "rm -rf / 被拒绝".into(),
            timestamp: "2026-12-16T12:00:00Z".into(),
        }
    }

    #[test]
    fn webhook_signature_is_deterministic_and_matches_hmac() {
        let body = build_webhook_body(&sample_message());
        let sig = webhook_signature("secret", &body);
        let expected = format!(
            "sha256={}",
            hex::encode(hmac_sha256(b"secret", body.as_bytes()))
        );
        assert_eq!(sig, expected);
        assert!(sig.starts_with("sha256="));
        let parsed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["event_type"], "policy_denied");
        assert_eq!(parsed["title"], "策略拦截");
    }

    #[test]
    fn feishu_signature_uses_timestamp_newline_secret_key() {
        let ts = 1700000000i64;
        let sign = feishu_sign(ts, "feishu-secret");
        let expected = base64_encode(&hmac_sha256(b"1700000000\nfeishu-secret", b""));
        assert_eq!(sign, expected);
    }

    #[test]
    fn feishu_body_includes_sign_only_when_secret_present() {
        let ts = 1700000000i64;
        let without = build_feishu_body(ts, None, &sample_message());
        assert_eq!(without["msg_type"], "text");
        assert!(without.get("sign").is_none());
        assert!(without["content"]["text"].as_str().unwrap().contains("策略拦截"));
        let with = build_feishu_body(ts, Some("s"), &sample_message());
        assert_eq!(with["timestamp"], "1700000000");
        assert_eq!(with["sign"], feishu_sign(ts, "s"));
    }
}

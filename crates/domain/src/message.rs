//! Message-center domain model: persisted notification messages and paging result.

use serde::{Deserialize, Serialize};

/// Message severity shown in the desktop message center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageLevel {
    Info,
    Success,
    Warning,
    Error,
}

impl MessageLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageLevel::Info => "info",
            MessageLevel::Success => "success",
            MessageLevel::Warning => "warning",
            MessageLevel::Error => "error",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "success" => MessageLevel::Success,
            "warning" => MessageLevel::Warning,
            "error" => MessageLevel::Error,
            _ => MessageLevel::Info,
        }
    }
}

/// Serializable metadata of an interactive action. The click handler itself only
/// exists in the running UI; after an application restart the action is shown
/// as historical (inert).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageActionMeta {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub dismiss: bool,
}

/// Persisted message-center entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: String,
    /// Dedupe key used for in-place updates and "do not show again in this run".
    #[serde(default)]
    pub key: Option<String>,
    pub level: MessageLevel,
    pub title: String,
    pub summary: String,
    pub content: String,
    pub page: String,
    #[serde(default)]
    pub page_id: Option<String>,
    /// Unix epoch milliseconds.
    pub created_at: i64,
    pub read: bool,
    pub muteable: bool,
    /// True when the message carries interactive actions.
    pub interactive: bool,
    #[serde(default)]
    pub actions: Vec<MessageActionMeta>,
}

/// Filter tabs in the message center panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageFilter {
    All,
    Unread,
    Interactive,
}

impl MessageFilter {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "unread" => MessageFilter::Unread,
            "interactive" => MessageFilter::Interactive,
            _ => MessageFilter::All,
        }
    }
}

/// Global counters independent of the current filter / page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCounts {
    pub total: u64,
    pub unread: u64,
    pub interactive: u64,
}

/// One page of message-center entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePage {
    pub items: Vec<MessageRecord>,
    /// Total entries matching the requested filter.
    pub total: u64,
    /// Effective (clamped) 1-based page number.
    pub page: u32,
    pub page_size: u32,
    pub counts: MessageCounts,
}

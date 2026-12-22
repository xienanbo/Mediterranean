use async_trait::async_trait;
use domain::{MessageCounts, MessageFilter, MessageRecord};

use crate::PortError;

/// Persistence contract for the desktop message center.
#[async_trait]
pub trait MessageStore: Send + Sync {
    /// Insert or update a message (matched by `id`).
    async fn upsert_message(&self, message: &MessageRecord) -> Result<(), PortError>;
    async fn get_message(&self, id: &str) -> Result<Option<MessageRecord>, PortError>;
    async fn set_message_read(&self, id: &str, read: bool) -> Result<bool, PortError>;
    /// Mark every unread message as read; returns the number of changed rows.
    async fn mark_all_messages_read(&self) -> Result<u64, PortError>;
    /// Mark all messages carrying `dedup_key` as read (used by "本次使用不再提示").
    async fn mark_messages_by_key_read(&self, key: &str) -> Result<u64, PortError>;
    async fn delete_message(&self, id: &str) -> Result<bool, PortError>;
    /// Delete all messages that are already read; returns the number of deleted rows.
    async fn clear_read_messages(&self) -> Result<u64, PortError>;
    async fn count_messages(&self, filter: MessageFilter) -> Result<u64, PortError>;
    async fn message_counts(&self) -> Result<MessageCounts, PortError>;
    /// Newest first, paginated with `offset` / `limit`.
    async fn list_messages(
        &self,
        filter: MessageFilter,
        offset: u64,
        limit: u64,
    ) -> Result<Vec<MessageRecord>, PortError>;
}

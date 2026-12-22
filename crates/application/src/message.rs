//! Message-center use cases: persisted notification history with server-side paging.

use domain::{MessageCounts, MessageFilter, MessagePage, MessageRecord};

use crate::error::AppError;
use crate::App;

pub const DEFAULT_MESSAGE_PAGE_SIZE: u32 = 20;
pub const MAX_MESSAGE_PAGE_SIZE: u32 = 100;

impl App {
    /// Insert or update a message-center entry (same `id` updates in place).
    pub async fn save_message(&self, message: MessageRecord) -> Result<(), AppError> {
        if message.id.trim().is_empty() {
            return Err(AppError::InvalidInput("message id is required".into()));
        }
        if message.title.trim().is_empty() {
            return Err(AppError::InvalidInput("message title is required".into()));
        }
        self.message_store.upsert_message(&message).await?;
        Ok(())
    }

    /// Fetch one page for the given filter; `page` is 1-based and clamped to the
    /// last page, `page_size` is clamped to `1..=100` (0 falls back to default).
    pub async fn list_message_page(
        &self,
        filter: MessageFilter,
        page: u32,
        page_size: u32,
    ) -> Result<MessagePage, AppError> {
        let total = self.message_store.count_messages(filter).await?;
        let (page, page_size, offset) = normalize_message_paging(total, page, page_size);
        let items = self
            .message_store
            .list_messages(filter, offset, u64::from(page_size))
            .await?;
        let counts = self.message_store.message_counts().await?;
        Ok(MessagePage {
            items,
            total,
            page,
            page_size,
            counts,
        })
    }

    pub async fn set_message_read(&self, id: &str, read: bool) -> Result<bool, AppError> {
        Ok(self.message_store.set_message_read(id, read).await?)
    }

    pub async fn mark_all_messages_read(&self) -> Result<u64, AppError> {
        Ok(self.message_store.mark_all_messages_read().await?)
    }

    pub async fn mark_messages_by_key_read(&self, key: &str) -> Result<u64, AppError> {
        Ok(self.message_store.mark_messages_by_key_read(key).await?)
    }

    pub async fn delete_message(&self, id: &str) -> Result<bool, AppError> {
        Ok(self.message_store.delete_message(id).await?)
    }

    pub async fn clear_read_messages(&self) -> Result<u64, AppError> {
        Ok(self.message_store.clear_read_messages().await?)
    }

    pub async fn message_counts(&self) -> Result<MessageCounts, AppError> {
        Ok(self.message_store.message_counts().await?)
    }
}

/// Clamp 1-based `page` to the available range and normalize `page_size`.
/// Returns `(effective_page, effective_page_size, offset)`.
pub fn normalize_message_paging(total: u64, page: u32, page_size: u32) -> (u32, u32, u64) {
    let page_size = if page_size == 0 {
        DEFAULT_MESSAGE_PAGE_SIZE
    } else {
        page_size.min(MAX_MESSAGE_PAGE_SIZE)
    };
    let total_pages = total.div_ceil(u64::from(page_size)).max(1) as u32;
    let page = page.max(1).min(total_pages);
    let offset = u64::from(page - 1) * u64::from(page_size);
    (page, page_size, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_is_clamped_and_defaults() {
        assert_eq!(normalize_message_paging(0, 3, 20), (1, 20, 0));
        assert_eq!(normalize_message_paging(45, 0, 20), (1, 20, 0));
        assert_eq!(normalize_message_paging(45, 3, 20), (3, 20, 40));
        assert_eq!(normalize_message_paging(45, 99, 20), (3, 20, 40));
        // page_size 0 falls back to default; oversized clamps to 100.
        assert_eq!(normalize_message_paging(45, 1, 0), (1, 20, 0));
        assert_eq!(normalize_message_paging(500, 1, 999), (1, 100, 0));
        assert_eq!(normalize_message_paging(45, 2, 10), (2, 10, 10));
    }
}

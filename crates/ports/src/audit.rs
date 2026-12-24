use async_trait::async_trait;
use domain::ActivityRecord;

use crate::PortError;

/// Data written to the activity log before it is persisted.
#[derive(Debug, Clone)]
pub struct NewActivity {
    pub ts: i64,
    pub actor: String,
    pub kind: String,
    pub target: String,
    pub command: Option<String>,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub summary: String,
}

#[async_trait]
pub trait ActivityStore: Send + Sync {
    async fn append_activity(&self, record: &NewActivity) -> Result<i64, PortError>;
    async fn list_activity(&self, limit: u32) -> Result<Vec<ActivityRecord>, PortError>;
}

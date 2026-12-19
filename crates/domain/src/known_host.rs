use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A trusted SSH host key fingerprint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnownHost {
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub updated_at: DateTime<Utc>,
}

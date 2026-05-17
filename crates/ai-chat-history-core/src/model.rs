use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::service::Service;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CaptureStatus {
    #[serde(rename = "title_only")]
    TitleOnly,
    #[serde(rename = "partial")]
    Partial,
    #[serde(rename = "complete")]
    Complete,
    #[serde(rename = "failed")]
    Failed,
}

impl CaptureStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptureStatus::TitleOnly => "title_only",
            CaptureStatus::Partial => "partial",
            CaptureStatus::Complete => "complete",
            CaptureStatus::Failed => "failed",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "title_only" => Some(CaptureStatus::TitleOnly),
            "partial" => Some(CaptureStatus::Partial),
            "complete" => Some(CaptureStatus::Complete),
            "failed" => Some(CaptureStatus::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConversationRecord {
    pub id: String,
    pub service: Service,
    pub conversation_id: Option<String>,
    pub title: String,
    pub url: String,
    pub canonical_url: String,
    pub browser: String,
    pub profile: String,
    pub visited_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    pub id: String,
    pub service: Service,
    pub title: String,
    pub url: String,
    pub browser: String,
    pub profile: String,
    pub last_seen_at: DateTime<Utc>,
    pub has_body: bool,
    pub capture_status: CaptureStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub services: Vec<Service>,
    pub browsers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndexBucket {
    pub label: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndexStatus {
    pub conversation_count: usize,
    pub visit_count: usize,
    pub body_count: usize,
    pub services: Vec<IndexBucket>,
    pub browsers: Vec<IndexBucket>,
    pub profiles: Vec<IndexBucket>,
    pub capture_sources: Vec<IndexBucket>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RetentionCleanupResult {
    pub conversations_deleted: usize,
    pub visits_deleted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialImportConversation {
    pub id: String,
    pub service: Service,
    pub conversation_id: Option<String>,
    pub title: String,
    pub url: String,
    pub canonical_url: String,
    pub exported_at: DateTime<Utc>,
    pub messages: Vec<OfficialImportMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialImportMessage {
    pub role: String,
    pub message_index: usize,
    pub text: String,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OfficialImportSummary {
    pub files_processed: usize,
    pub conversations_imported: usize,
    pub messages_imported: usize,
    pub conversations_created: usize,
    pub conversations_updated: usize,
    pub messages_replaced: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OfficialImportBodyDeleteResult {
    pub conversations_updated: usize,
    pub messages_deleted: usize,
}

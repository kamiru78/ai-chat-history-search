use anyhow::{Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;

use crate::model::{
    CaptureSourceDescriptor, CaptureSourceType, CaptureStatus, CapturedConversation,
    CapturedMessage,
};
use crate::service::Service;

#[derive(Debug, Clone)]
struct RawWebSessionMessage {
    role: String,
    text: String,
    created_at: Option<DateTime<Utc>>,
    original_index: usize,
}

pub fn parse_chatgpt_conversation_detail_json(
    contents: &str,
    captured_at: DateTime<Utc>,
) -> Result<CapturedConversation> {
    let value: Value = serde_json::from_str(contents)?;
    captured_chatgpt_conversation_detail(&value, captured_at)
}

pub fn parse_chatgpt_conversation_list_json(
    contents: &str,
    captured_at: DateTime<Utc>,
) -> Result<Vec<CapturedConversation>> {
    let value: Value = serde_json::from_str(contents)?;
    let items =
        chatgpt_conversation_items(&value).context("ChatGPT conversation list is missing items")?;
    let conversations = items
        .iter()
        .filter_map(|item| captured_chatgpt_conversation_list_item(item, captured_at))
        .collect();

    Ok(conversations)
}

fn captured_chatgpt_conversation_detail(
    value: &Value,
    captured_at: DateTime<Utc>,
) -> Result<CapturedConversation> {
    let conversation_id = string_field(value, &["conversation_id", "id"])
        .context("ChatGPT conversation detail is missing conversation_id")?;
    let mapping = value
        .get("mapping")
        .and_then(Value::as_object)
        .context("ChatGPT conversation detail is missing mapping")?;
    let mut messages = extract_chatgpt_messages(mapping.values());
    let observed_at = number_datetime_field(value, &["update_time", "create_time"])
        .or_else(|| latest_message_time(&messages))
        .unwrap_or(captured_at);
    let title = string_field(value, &["title"])
        .unwrap_or("Untitled ChatGPT conversation")
        .trim()
        .to_owned();
    let url = format!("https://chatgpt.com/c/{conversation_id}");

    reindex_messages(&mut messages);
    let capture_status = if messages.is_empty() {
        CaptureStatus::TitleOnly
    } else {
        CaptureStatus::Complete
    };

    Ok(CapturedConversation {
        id: format!("{}:{conversation_id}", Service::ChatGpt.as_str()),
        service: Service::ChatGpt,
        conversation_id: Some(conversation_id.to_owned()),
        title,
        url: url.clone(),
        canonical_url: url,
        captured_at: observed_at,
        capture_status,
        source: chatgpt_web_session_source(),
        messages: messages
            .into_iter()
            .map(|message| CapturedMessage {
                role: message.role,
                message_index: message.original_index,
                text: message.text,
                created_at: message.created_at,
            })
            .collect(),
    })
}

fn captured_chatgpt_conversation_list_item(
    item: &Value,
    captured_at: DateTime<Utc>,
) -> Option<CapturedConversation> {
    let conversation_id = string_field(item, &["id", "conversation_id"])?;
    let observed_at = number_datetime_field(item, &["update_time", "create_time"])
        .or_else(|| string_datetime_field(item, &["updated_at", "created_at"]))
        .unwrap_or(captured_at);
    let title = string_field(item, &["title"])
        .unwrap_or("Untitled ChatGPT conversation")
        .trim()
        .to_owned();
    let url = string_field(item, &["url"])
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://chatgpt.com/c/{conversation_id}"));
    let canonical_url = format!("https://chatgpt.com/c/{conversation_id}");

    Some(CapturedConversation {
        id: format!("{}:{conversation_id}", Service::ChatGpt.as_str()),
        service: Service::ChatGpt,
        conversation_id: Some(conversation_id.to_owned()),
        title,
        url,
        canonical_url,
        captured_at: observed_at,
        capture_status: CaptureStatus::TitleOnly,
        source: chatgpt_web_session_source(),
        messages: Vec::new(),
    })
}

fn chatgpt_conversation_items(value: &Value) -> Option<&Vec<Value>> {
    value.as_array().or_else(|| {
        value
            .get("items")
            .or_else(|| value.get("conversations"))
            .and_then(Value::as_array)
    })
}

fn chatgpt_web_session_source() -> CaptureSourceDescriptor {
    CaptureSourceDescriptor {
        source_type: CaptureSourceType::WebSessionCapture,
        account_label: "ChatGPT Web session".to_owned(),
        workspace_label: Service::ChatGpt.display_name().to_owned(),
        permission_scope: "user_initiated_web_session_capture".to_owned(),
    }
}

fn extract_chatgpt_messages<'a>(
    nodes: impl Iterator<Item = &'a Value>,
) -> Vec<RawWebSessionMessage> {
    let mut messages = Vec::new();

    for (index, node) in nodes.enumerate() {
        let Some(message) = node.get("message").filter(|value| !value.is_null()) else {
            continue;
        };
        let role = message
            .pointer("/author/role")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let text = chatgpt_content_text(message.get("content"));
        if text.trim().is_empty() {
            continue;
        }

        messages.push(RawWebSessionMessage {
            role,
            text,
            created_at: number_datetime_field(message, &["create_time"]),
            original_index: index,
        });
    }

    sort_messages(&mut messages);
    messages
}

fn chatgpt_content_text(content: Option<&Value>) -> String {
    let Some(content) = content else {
        return String::new();
    };
    let mut parts = Vec::new();

    if let Some(values) = content.get("parts").and_then(Value::as_array) {
        for value in values {
            if let Some(text) = value.as_str() {
                parts.push(text.to_owned());
            } else if let Some(text) = string_field(value, &["text", "content"]) {
                parts.push(text.to_owned());
            }
        }
    }

    if parts.is_empty() {
        if let Some(text) = string_field(content, &["text", "content"]) {
            parts.push(text.to_owned());
        }
    }

    parts.join("\n")
}

fn string_field<'a>(value: &'a Value, fields: &[&str]) -> Option<&'a str> {
    fields
        .iter()
        .find_map(|field| value.get(*field).and_then(Value::as_str))
}

fn number_datetime_field(value: &Value, fields: &[&str]) -> Option<DateTime<Utc>> {
    fields
        .iter()
        .find_map(|field| value.get(*field).and_then(Value::as_f64))
        .and_then(epoch_seconds_to_datetime)
}

fn string_datetime_field(value: &Value, fields: &[&str]) -> Option<DateTime<Utc>> {
    fields
        .iter()
        .find_map(|field| value.get(*field).and_then(Value::as_str))
        .and_then(|value| {
            DateTime::parse_from_rfc3339(value)
                .ok()
                .map(|datetime| datetime.with_timezone(&Utc))
        })
}

fn epoch_seconds_to_datetime(seconds: f64) -> Option<DateTime<Utc>> {
    if !seconds.is_finite() {
        return None;
    }

    let whole_seconds = seconds.trunc() as i64;
    let nanos = ((seconds.fract().abs() * 1_000_000_000.0).round() as u32).min(999_999_999);
    Utc.timestamp_opt(whole_seconds, nanos).single()
}

fn latest_message_time(messages: &[RawWebSessionMessage]) -> Option<DateTime<Utc>> {
    messages
        .iter()
        .filter_map(|message| message.created_at)
        .max()
}

fn sort_messages(messages: &mut [RawWebSessionMessage]) {
    messages.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.original_index.cmp(&right.original_index))
    });
}

fn reindex_messages(messages: &mut [RawWebSessionMessage]) {
    for (index, message) in messages.iter_mut().enumerate() {
        message.original_index = index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{ConnectionOptions, ConversationStore};
    use std::path::PathBuf;

    #[test]
    fn parses_chatgpt_current_conversation_detail() -> Result<()> {
        let captured = parse_chatgpt_conversation_detail_json(
            r#"
            {
              "conversation_id": "abc-123",
              "title": "Enterprise search design",
              "create_time": 1779072000.0,
              "update_time": 1779072060.0,
              "mapping": {
                "system": {
                  "id": "system",
                  "message": null,
                  "children": ["user-1"]
                },
                "assistant-1": {
                  "id": "assistant-1",
                  "message": {
                    "author": { "role": "assistant" },
                    "create_time": 1779072050.0,
                    "content": { "parts": ["Use Web Session Capture."] }
                  },
                  "parent": "user-1",
                  "children": []
                },
                "user-1": {
                  "id": "user-1",
                  "message": {
                    "author": { "role": "user" },
                    "create_time": 1779072010.0,
                    "content": {
                      "content_type": "multimodal_text",
                      "parts": [{ "text": "I need immediate Enterprise search." }]
                    }
                  },
                  "parent": "system",
                  "children": ["assistant-1"]
                }
              }
            }
            "#,
            Utc::now(),
        )?;

        assert_eq!(captured.id, "chatgpt:abc-123");
        assert_eq!(captured.service, Service::ChatGpt);
        assert_eq!(captured.title, "Enterprise search design");
        assert_eq!(captured.url, "https://chatgpt.com/c/abc-123");
        assert_eq!(captured.capture_status, CaptureStatus::Complete);
        assert_eq!(
            captured.source.source_type,
            CaptureSourceType::WebSessionCapture
        );
        assert_eq!(
            captured.source.permission_scope,
            "user_initiated_web_session_capture"
        );
        assert_eq!(captured.messages.len(), 2);
        assert_eq!(captured.messages[0].role, "user");
        assert_eq!(captured.messages[0].message_index, 0);
        assert_eq!(
            captured.messages[0].text,
            "I need immediate Enterprise search."
        );
        assert_eq!(captured.messages[1].role, "assistant");
        assert_eq!(captured.messages[1].message_index, 1);
        assert_eq!(captured.messages[1].text, "Use Web Session Capture.");
        Ok(())
    }

    #[test]
    fn rejects_chatgpt_detail_without_mapping() {
        let result = parse_chatgpt_conversation_detail_json(
            r#"{ "conversation_id": "abc-123", "title": "missing mapping" }"#,
            Utc::now(),
        );

        assert!(result.is_err());
    }

    #[test]
    fn parses_chatgpt_history_list_and_saves_diffs() -> Result<()> {
        let captured_at = epoch_seconds_to_datetime(1779073000.0).unwrap();
        let first = parse_chatgpt_conversation_list_json(
            r#"
            {
              "items": [
                {
                  "id": "recent-1",
                  "title": "Old Enterprise title",
                  "update_time": 1779072100.0
                },
                {
                  "id": "recent-2",
                  "title": "Second session",
                  "create_time": 1779072000.0
                }
              ]
            }
            "#,
            captured_at,
        )?;
        let second = parse_chatgpt_conversation_list_json(
            r#"
            {
              "items": [
                {
                  "id": "recent-1",
                  "title": "Updated Enterprise title",
                  "update_time": 1779072200.0
                }
              ]
            }
            "#,
            captured_at,
        )?;
        let db = TestDb::new("chatgpt-history-list-diff");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;

        let first_summary = store.import_captured_conversations(&first)?;
        let second_summary = store.import_captured_conversations(&second)?;
        let results = store.search("Updated Enterprise", 10)?;
        let status = store.index_status()?;

        assert_eq!(first.len(), 2);
        assert_eq!(first[0].capture_status, CaptureStatus::TitleOnly);
        assert_eq!(first_summary.conversations_created, 2);
        assert_eq!(second_summary.conversations_created, 0);
        assert_eq!(second_summary.conversations_updated, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "chatgpt:recent-1");
        assert_eq!(status.conversation_count, 2);
        assert!(status.capture_sources.iter().any(|bucket| bucket.label
            == CaptureSourceType::WebSessionCapture.as_str()
            && bucket.count == 1));
        Ok(())
    }

    struct TestDb {
        path: PathBuf,
    }

    impl TestDb {
        fn new(label: &str) -> Self {
            let unique = Utc::now().timestamp_nanos_opt().unwrap_or_default().abs();
            let path = std::env::temp_dir().join(format!(
                "ai-chat-history-{label}-{}-{unique}.sqlite3",
                std::process::id()
            ));
            Self { path }
        }

        fn path(&self) -> PathBuf {
            self.path.clone()
        }
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_file(self.path.with_extension("sqlite3-wal"));
            let _ = std::fs::remove_file(self.path.with_extension("sqlite3-shm"));
        }
    }
}

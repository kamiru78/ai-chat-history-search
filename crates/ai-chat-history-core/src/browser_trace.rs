use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::db::ConversationStore;
use crate::model::{
    CaptureImportSummary, CaptureSourceDescriptor, CaptureSourceType, CaptureStatus,
    CapturedConversation, CapturedMessage,
};
use crate::service::{classify_url, normalize_url, Service};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawTraceFile {
    Wrapped(RawTraceWrapped),
    Conversations(Vec<RawTraceConversation>),
    Conversation(RawTraceConversation),
}

#[derive(Debug, Deserialize)]
struct RawTraceWrapped {
    conversations: Vec<RawTraceConversation>,
}

#[derive(Debug, Deserialize)]
struct RawTraceConversation {
    id: Option<String>,
    source_type: Option<String>,
    service: Option<String>,
    conversation_id: Option<String>,
    title: Option<String>,
    url: String,
    canonical_url: Option<String>,
    captured_at: Option<DateTime<Utc>>,
    capture_status: Option<String>,
    account_label: Option<String>,
    workspace_label: Option<String>,
    permission_scope: Option<String>,
    messages: Option<Vec<RawTraceMessage>>,
}

#[derive(Debug, Deserialize)]
struct RawTraceMessage {
    role: Option<String>,
    index: Option<usize>,
    message_index: Option<usize>,
    text: String,
    created_at: Option<DateTime<Utc>>,
}

pub fn import_browser_trace_file(
    store: &mut ConversationStore,
    path: &Path,
) -> Result<CaptureImportSummary> {
    let conversations = parse_browser_trace_file(path)?;
    store.import_captured_conversations(&conversations)
}

pub fn preview_browser_trace_file(path: &Path) -> Result<CaptureImportSummary> {
    let conversations = parse_browser_trace_file(path)?;
    Ok(summary_for_conversations(&conversations))
}

pub fn import_web_session_capture_file(
    store: &mut ConversationStore,
    path: &Path,
) -> Result<CaptureImportSummary> {
    let conversations = parse_web_session_capture_file(path)?;
    store.import_captured_conversations(&conversations)
}

pub fn import_web_session_capture_json(
    store: &mut ConversationStore,
    contents: &str,
) -> Result<CaptureImportSummary> {
    let conversations = parse_web_session_capture_json(contents)?;
    store.import_captured_conversations(&conversations)
}

pub fn preview_web_session_capture_file(path: &Path) -> Result<CaptureImportSummary> {
    let conversations = parse_web_session_capture_file(path)?;
    Ok(summary_for_conversations(&conversations))
}

pub fn preview_web_session_capture_json(contents: &str) -> Result<CaptureImportSummary> {
    let conversations = parse_web_session_capture_json(contents)?;
    Ok(summary_for_conversations(&conversations))
}

fn parse_browser_trace_file(path: &Path) -> Result<Vec<CapturedConversation>> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    parse_browser_trace_json(&contents)
        .with_context(|| format!("failed to parse browser trace {}", path.display()))
}

fn parse_web_session_capture_file(path: &Path) -> Result<Vec<CapturedConversation>> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    parse_web_session_capture_json(&contents)
        .with_context(|| format!("failed to parse web session capture {}", path.display()))
}

fn parse_browser_trace_json(contents: &str) -> Result<Vec<CapturedConversation>> {
    parse_capture_json(contents, CaptureImportKind::BrowserTrace)
}

fn parse_web_session_capture_json(contents: &str) -> Result<Vec<CapturedConversation>> {
    parse_capture_json(contents, CaptureImportKind::WebSessionCapture)
}

fn parse_capture_json(
    contents: &str,
    kind: CaptureImportKind,
) -> Result<Vec<CapturedConversation>> {
    let raw: RawTraceFile = serde_json::from_str(contents)?;
    let conversations = match raw {
        RawTraceFile::Wrapped(wrapped) => wrapped.conversations,
        RawTraceFile::Conversations(conversations) => conversations,
        RawTraceFile::Conversation(conversation) => vec![conversation],
    };

    if conversations.is_empty() {
        bail!("{} contains no conversations", kind.input_label());
    }

    conversations
        .into_iter()
        .map(|raw| captured_from_raw_trace(raw, kind))
        .collect()
}

fn captured_from_raw_trace(
    raw: RawTraceConversation,
    kind: CaptureImportKind,
) -> Result<CapturedConversation> {
    let classified = classify_url(&raw.url);
    let service = parse_service(
        raw.service.as_deref(),
        classified.as_ref().map(|item| item.service),
        kind,
    )?;
    let source_type = parse_source_type(raw.source_type.as_deref(), kind)?;
    let conversation_id = raw.conversation_id.or_else(|| {
        classified
            .as_ref()
            .and_then(|item| item.conversation_id.clone())
    });
    let canonical_url = raw
        .canonical_url
        .or_else(|| classified.as_ref().map(|item| item.canonical_url.clone()))
        .unwrap_or_else(|| normalize_url(&raw.url));
    let captured_at = raw.captured_at.unwrap_or_else(Utc::now);
    let messages = raw
        .messages
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(captured_message_from_raw_trace)
        .collect::<Vec<_>>();
    let has_text = messages
        .iter()
        .any(|message| !message.text.trim().is_empty());
    let capture_status = raw
        .capture_status
        .as_deref()
        .and_then(CaptureStatus::from_str)
        .unwrap_or(if has_text {
            CaptureStatus::Partial
        } else {
            CaptureStatus::TitleOnly
        });
    let id = raw.id.unwrap_or_else(|| {
        stable_trace_id(
            service,
            conversation_id.as_deref(),
            &canonical_url,
            captured_at,
        )
    });

    Ok(CapturedConversation {
        id,
        service,
        conversation_id,
        title: raw.title.unwrap_or_default(),
        url: raw.url,
        canonical_url,
        captured_at,
        capture_status,
        source: CaptureSourceDescriptor {
            source_type,
            account_label: raw
                .account_label
                .unwrap_or_else(|| kind.default_account_label().to_owned()),
            workspace_label: raw
                .workspace_label
                .unwrap_or_else(|| service.display_name().to_owned()),
            permission_scope: raw
                .permission_scope
                .unwrap_or_else(|| kind.default_permission_scope().to_owned()),
        },
        messages,
    })
}

fn captured_message_from_raw_trace(
    (fallback_index, raw): (usize, RawTraceMessage),
) -> CapturedMessage {
    CapturedMessage {
        role: raw.role.unwrap_or_else(|| "unknown".to_owned()),
        message_index: raw.message_index.or(raw.index).unwrap_or(fallback_index),
        text: raw.text,
        created_at: raw.created_at,
    }
}

fn parse_service(
    raw: Option<&str>,
    classified: Option<Service>,
    kind: CaptureImportKind,
) -> Result<Service> {
    if let Some(raw) = raw {
        let service = Service::from_str(raw)
            .with_context(|| format!("unsupported {} service: {raw}", kind.input_label()))?;
        if let Some(classified) = classified {
            if service != classified {
                bail!("{} service does not match URL: {raw}", kind.input_label());
            }
        }
        return Ok(service);
    }

    classified.context(format!(
        "{} URL is not a supported AI chat conversation",
        kind.input_label()
    ))
}

fn parse_source_type(raw: Option<&str>, kind: CaptureImportKind) -> Result<CaptureSourceType> {
    let expected = kind.source_type();
    let Some(raw) = raw else {
        return Ok(expected);
    };
    let parsed = CaptureSourceType::from_str(raw)
        .with_context(|| format!("unsupported {} source_type: {raw}", kind.input_label()))?;
    if parsed != expected {
        bail!(
            "{} source_type must be {}, got {}",
            kind.input_label(),
            expected.as_str(),
            parsed.as_str()
        );
    }
    Ok(parsed)
}

fn stable_trace_id(
    service: Service,
    conversation_id: Option<&str>,
    canonical_url: &str,
    captured_at: DateTime<Utc>,
) -> String {
    if let Some(conversation_id) = conversation_id {
        return format!("{}:{}", service.as_str(), conversation_id);
    }

    let mut hash = 0xcbf29ce484222325_u64;
    for byte in format!("{}:{canonical_url}:{}", service.as_str(), captured_at).bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{}:trace:{hash:016x}", service.as_str())
}

fn summary_for_conversations(conversations: &[CapturedConversation]) -> CaptureImportSummary {
    CaptureImportSummary {
        conversations_imported: conversations.len(),
        messages_imported: conversations
            .iter()
            .flat_map(|conversation| &conversation.messages)
            .filter(|message| !message.text.trim().is_empty())
            .count(),
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureImportKind {
    BrowserTrace,
    WebSessionCapture,
}

impl CaptureImportKind {
    fn source_type(self) -> CaptureSourceType {
        match self {
            CaptureImportKind::BrowserTrace => CaptureSourceType::BrowserTrace,
            CaptureImportKind::WebSessionCapture => CaptureSourceType::WebSessionCapture,
        }
    }

    fn input_label(self) -> &'static str {
        match self {
            CaptureImportKind::BrowserTrace => "browser trace",
            CaptureImportKind::WebSessionCapture => "web session capture",
        }
    }

    fn default_account_label(self) -> &'static str {
        match self {
            CaptureImportKind::BrowserTrace => "Browser trace",
            CaptureImportKind::WebSessionCapture => "Web session capture",
        }
    }

    fn default_permission_scope(self) -> &'static str {
        match self {
            CaptureImportKind::BrowserTrace => "user_initiated_browser_trace",
            CaptureImportKind::WebSessionCapture => "user_initiated_web_session_capture",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wrapped_browser_trace_json() -> Result<()> {
        let parsed = parse_browser_trace_json(
            r#"
            {
              "conversations": [
                {
                  "service": "chatgpt",
                  "url": "https://chatgpt.com/c/abc-123",
                  "title": "Trace capture",
                  "captured_at": "2026-05-17T10:00:00Z",
                  "messages": [
                    { "role": "user", "index": 0, "text": "hello trace" }
                  ]
                }
              ]
            }
            "#,
        )?;

        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "chatgpt:abc-123");
        assert_eq!(parsed[0].service, Service::ChatGpt);
        assert_eq!(parsed[0].capture_status, CaptureStatus::Partial);
        assert_eq!(
            parsed[0].source.source_type,
            CaptureSourceType::BrowserTrace
        );
        assert_eq!(parsed[0].messages[0].text, "hello trace");
        Ok(())
    }

    #[test]
    fn rejects_service_url_mismatch() {
        let result = parse_browser_trace_json(
            r#"
            {
              "service": "claude",
              "url": "https://chatgpt.com/c/abc-123",
              "messages": []
            }
            "#,
        );

        assert!(result.is_err());
    }

    #[test]
    fn parses_web_session_capture_json_as_web_session_source() -> Result<()> {
        let parsed = parse_web_session_capture_json(
            r#"
            {
              "source_type": "web_session_capture",
              "service": "chatgpt",
              "url": "https://chatgpt.com/c/enterprise-session",
              "title": "Enterprise session capture",
              "captured_at": "2026-05-18T09:00:00Z",
              "capture_status": "complete",
              "messages": [
                { "role": "user", "message_index": 0, "text": "find this later" },
                { "role": "assistant", "message_index": 1, "text": "stored locally" }
              ]
            }
            "#,
        )?;

        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "chatgpt:enterprise-session");
        assert_eq!(
            parsed[0].source.source_type,
            CaptureSourceType::WebSessionCapture
        );
        assert_eq!(
            parsed[0].source.permission_scope,
            "user_initiated_web_session_capture"
        );
        assert_eq!(parsed[0].capture_status, CaptureStatus::Complete);
        assert_eq!(parsed[0].messages.len(), 2);
        Ok(())
    }

    #[test]
    fn rejects_mismatched_web_session_source_type() {
        let result = parse_web_session_capture_json(
            r#"
            {
              "source_type": "browser_trace",
              "service": "chatgpt",
              "url": "https://chatgpt.com/c/enterprise-session",
              "messages": []
            }
            "#,
        );

        assert!(result.is_err());
    }
}

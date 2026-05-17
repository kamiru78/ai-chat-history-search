use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use zip::ZipArchive;

use crate::db::ConversationStore;
use crate::model::{OfficialImportConversation, OfficialImportMessage, OfficialImportSummary};
use crate::service::{classify_url, normalize_url, Service};

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedOfficialExport {
    files_processed: usize,
    conversations: Vec<OfficialImportConversation>,
}

#[derive(Debug, Clone)]
struct RawMessage {
    role: String,
    text: String,
    created_at: Option<DateTime<Utc>>,
    original_index: usize,
}

pub fn import_official_export_file(
    store: &mut ConversationStore,
    path: &Path,
) -> Result<OfficialImportSummary> {
    let parsed = parse_official_export_file(path)?;
    let mut summary = store.import_official_conversations(&parsed.conversations)?;
    summary.files_processed = parsed.files_processed;
    Ok(summary)
}

pub fn preview_official_export_file(path: &Path) -> Result<OfficialImportSummary> {
    let parsed = parse_official_export_file(path)?;
    Ok(summary_for_parsed_export(&parsed))
}

fn summary_for_parsed_export(parsed: &ParsedOfficialExport) -> OfficialImportSummary {
    OfficialImportSummary {
        files_processed: parsed.files_processed,
        conversations_imported: parsed.conversations.len(),
        messages_imported: parsed
            .conversations
            .iter()
            .flat_map(|conversation| &conversation.messages)
            .filter(|message| !message.text.trim().is_empty())
            .count(),
        ..Default::default()
    }
}

fn parse_official_export_file(path: &Path) -> Result<ParsedOfficialExport> {
    if path.extension().and_then(|value| value.to_str()) == Some("zip") {
        return parse_zip_export(path);
    }

    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let source_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("export.json");

    parse_json_export(&contents, source_name)?.with_context(|| {
        format!(
            "unsupported official export format: {}",
            path.file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("selected file")
        )
    })
}

fn parse_zip_export(path: &Path) -> Result<ParsedOfficialExport> {
    let file = File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let mut archive = ZipArchive::new(file)
        .with_context(|| format!("failed to read zip archive {}", path.display()))?;
    let mut parsed = ParsedOfficialExport {
        files_processed: 0,
        conversations: Vec::new(),
    };

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }

        let name = entry.name().to_owned();
        let lower_name = name.to_ascii_lowercase();
        if !lower_name.ends_with(".json")
            && !lower_name.ends_with(".html")
            && !lower_name.ends_with(".htm")
        {
            continue;
        }

        let mut contents = String::new();
        entry
            .read_to_string(&mut contents)
            .with_context(|| format!("failed to read {name} from {}", path.display()))?;

        let next = if lower_name.ends_with(".json") {
            parse_json_export(&contents, &name)?
        } else {
            parse_html_export(&contents)
        };

        if let Some(next) = next {
            parsed.files_processed += next.files_processed;
            parsed.conversations.extend(next.conversations);
        }
    }

    if parsed.conversations.is_empty() {
        bail!(
            "supported official export data was not found in {}",
            path.display()
        );
    }

    Ok(parsed)
}

fn parse_json_export(contents: &str, source_name: &str) -> Result<Option<ParsedOfficialExport>> {
    let value: Value = serde_json::from_str(contents)
        .with_context(|| format!("failed to parse JSON export file {source_name}"))?;

    if let Some(conversations) = parse_chatgpt_export(&value) {
        return Ok(Some(ParsedOfficialExport {
            files_processed: 1,
            conversations,
        }));
    }

    if let Some(conversations) = parse_claude_export(&value) {
        return Ok(Some(ParsedOfficialExport {
            files_processed: 1,
            conversations,
        }));
    }

    if let Some(conversations) = parse_gemini_activity_export(&value) {
        return Ok(Some(ParsedOfficialExport {
            files_processed: 1,
            conversations,
        }));
    }

    Ok(None)
}

fn parse_html_export(contents: &str) -> Option<ParsedOfficialExport> {
    parse_gemini_takeout_html_export(contents).map(|conversations| ParsedOfficialExport {
        files_processed: 1,
        conversations,
    })
}

fn parse_chatgpt_export(value: &Value) -> Option<Vec<OfficialImportConversation>> {
    let conversations = conversation_array(value)?;
    if !conversations
        .iter()
        .any(|conversation| conversation.get("mapping").is_some())
    {
        return None;
    }

    let mut imported = Vec::new();
    for conversation in conversations {
        let Some(id) = string_field(conversation, &["id"]) else {
            continue;
        };
        let Some(mapping) = conversation.get("mapping").and_then(Value::as_object) else {
            continue;
        };
        let mut messages = extract_chatgpt_messages(mapping.values());
        let exported_at = number_datetime_field(conversation, &["update_time", "create_time"])
            .or_else(|| latest_message_time(&messages))
            .unwrap_or_else(Utc::now);
        let title = string_field(conversation, &["title"])
            .unwrap_or("Untitled ChatGPT conversation")
            .trim()
            .to_owned();
        let url = format!("https://chatgpt.com/c/{id}");

        reindex_messages(&mut messages);
        imported.push(OfficialImportConversation {
            id: format!("{}:{id}", Service::ChatGpt.as_str()),
            service: Service::ChatGpt,
            conversation_id: Some(id.to_owned()),
            title,
            url: url.clone(),
            canonical_url: url,
            exported_at,
            messages: messages.into_iter().map(Into::into).collect(),
        });
    }

    if imported.is_empty() {
        None
    } else {
        Some(imported)
    }
}

fn extract_chatgpt_messages<'a>(nodes: impl Iterator<Item = &'a Value>) -> Vec<RawMessage> {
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

        messages.push(RawMessage {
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

fn parse_claude_export(value: &Value) -> Option<Vec<OfficialImportConversation>> {
    let conversations = conversation_array(value)?;
    if !conversations.iter().any(|conversation| {
        conversation.get("chat_messages").is_some() || conversation.get("messages").is_some()
    }) {
        return None;
    }

    let mut imported = Vec::new();
    for conversation in conversations {
        let Some(id) = string_field(conversation, &["uuid", "id"]) else {
            continue;
        };
        let mut messages = extract_claude_messages(conversation);
        let exported_at = rfc3339_datetime_field(conversation, &["updated_at", "created_at"])
            .or_else(|| latest_message_time(&messages))
            .unwrap_or_else(Utc::now);
        let title = string_field(conversation, &["name", "title"])
            .unwrap_or("Untitled Claude conversation")
            .trim()
            .to_owned();
        let url = format!("https://claude.ai/chat/{id}");

        reindex_messages(&mut messages);
        imported.push(OfficialImportConversation {
            id: format!("{}:{id}", Service::Claude.as_str()),
            service: Service::Claude,
            conversation_id: Some(id.to_owned()),
            title,
            url: url.clone(),
            canonical_url: url,
            exported_at,
            messages: messages.into_iter().map(Into::into).collect(),
        });
    }

    if imported.is_empty() {
        None
    } else {
        Some(imported)
    }
}

fn extract_claude_messages(conversation: &Value) -> Vec<RawMessage> {
    let values = conversation
        .get("chat_messages")
        .or_else(|| conversation.get("messages"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let mut messages = Vec::new();

    for (index, message) in values.enumerate() {
        let text = text_from_value(
            message
                .get("text")
                .or_else(|| message.get("content"))
                .or_else(|| message.get("message")),
        );
        if text.trim().is_empty() {
            continue;
        }

        messages.push(RawMessage {
            role: normalize_role(
                string_field(message, &["sender", "role", "author"]).unwrap_or("unknown"),
            ),
            text,
            created_at: rfc3339_datetime_field(message, &["created_at", "updated_at"]),
            original_index: index,
        });
    }

    sort_messages(&mut messages);
    messages
}

fn parse_gemini_activity_export(value: &Value) -> Option<Vec<OfficialImportConversation>> {
    let records = value.as_array()?;
    let mut imported = Vec::new();

    for (index, record) in records.iter().enumerate() {
        if !is_gemini_activity_record(record) {
            continue;
        }

        let title =
            clean_export_text(string_field(record, &["title"]).unwrap_or("Gemini activity"));
        let detail_text = gemini_activity_text(record);
        let exported_at = rfc3339_datetime_field(record, &["time"]).unwrap_or_else(Utc::now);
        let url = string_field(record, &["titleUrl"])
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "https://gemini.google.com/app".to_owned());
        let classified = classify_url(&url);
        let canonical_url = classified
            .as_ref()
            .map(|classified| classified.canonical_url.clone())
            .unwrap_or_else(|| normalize_url(&url));
        let conversation_id = classified
            .as_ref()
            .and_then(|classified| classified.conversation_id.clone());
        let id_tail = conversation_id.clone().unwrap_or_else(|| {
            format!(
                "export-{:x}",
                stable_hash(&format!("{canonical_url}:{exported_at}:{index}:{title}"))
            )
        });

        imported.push(OfficialImportConversation {
            id: format!("{}:{id_tail}", Service::Gemini.as_str()),
            service: Service::Gemini,
            conversation_id,
            title: if title.is_empty() {
                "Gemini activity".to_owned()
            } else {
                title
            },
            url,
            canonical_url,
            exported_at,
            messages: vec![OfficialImportMessage {
                role: "user".to_owned(),
                message_index: 0,
                text: detail_text,
                created_at: Some(exported_at),
            }],
        });
    }

    if imported.is_empty() {
        None
    } else {
        Some(imported)
    }
}

fn parse_gemini_takeout_html_export(contents: &str) -> Option<Vec<OfficialImportConversation>> {
    if !contents.contains("outer-cell")
        || !(contents.contains("gemini.google.com")
            || contains_ascii_case_insensitive(contents, "gemini"))
    {
        return None;
    }

    let mut imported = Vec::new();
    for (index, block) in outer_cell_blocks(contents).into_iter().enumerate() {
        if !(block.contains("gemini.google.com")
            || contains_ascii_case_insensitive(block, "gemini"))
        {
            continue;
        }

        let detail_text = html_content_cells(block)
            .into_iter()
            .filter(|cell| {
                !cell.class.contains("mdl-typography--text-right")
                    && !cell.class.contains("mdl-typography--caption")
            })
            .map(|cell| html_fragment_to_text(&cell.html))
            .find(|text| !text.trim().is_empty());
        let Some(detail_text) = detail_text else {
            continue;
        };

        let header_title = extract_html_title(block)
            .map(html_fragment_to_text)
            .filter(|value| !value.trim().is_empty());
        let title = title_from_text(&detail_text)
            .or(header_title)
            .unwrap_or_else(|| "Gemini activity".to_owned());
        let url = first_href_containing(block, "gemini.google.com/app")
            .unwrap_or_else(|| "https://gemini.google.com/app".to_owned());
        let classified = classify_url(&url);
        let canonical_url = classified
            .as_ref()
            .map(|classified| classified.canonical_url.clone())
            .unwrap_or_else(|| normalize_url(&url));
        let conversation_id = classified
            .as_ref()
            .and_then(|classified| classified.conversation_id.clone());
        let exported_at = Utc::now();
        let id_tail = conversation_id.clone().unwrap_or_else(|| {
            format!(
                "export-{:x}",
                stable_hash(&format!("{canonical_url}:{index}:{title}"))
            )
        });

        imported.push(OfficialImportConversation {
            id: format!("{}:{id_tail}", Service::Gemini.as_str()),
            service: Service::Gemini,
            conversation_id,
            title,
            url,
            canonical_url,
            exported_at,
            messages: vec![OfficialImportMessage {
                role: "user".to_owned(),
                message_index: 0,
                text: detail_text,
                created_at: Some(exported_at),
            }],
        });
    }

    if imported.is_empty() {
        None
    } else {
        Some(imported)
    }
}

fn is_gemini_activity_record(record: &Value) -> bool {
    string_field(record, &["header"])
        .is_some_and(|value| value.to_ascii_lowercase().contains("gemini"))
        || string_field(record, &["titleUrl"])
            .is_some_and(|value| value.contains("gemini.google.com"))
        || record
            .get("products")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|value| value.to_ascii_lowercase().contains("gemini"))
}

fn gemini_activity_text(record: &Value) -> String {
    let mut parts = Vec::new();

    for field in ["title", "titleUrl"] {
        if let Some(value) = string_field(record, &[field]) {
            parts.push(clean_export_text(value));
        }
    }

    for array_name in ["subtitles", "details"] {
        for item in record
            .get(array_name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(value) = string_field(item, &["name"]) {
                parts.push(clean_export_text(value));
            }
        }
    }

    parts
        .into_iter()
        .filter(|value| !value.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn conversation_array(value: &Value) -> Option<&Vec<Value>> {
    value.as_array().or_else(|| {
        value
            .get("conversations")
            .or_else(|| value.get("chats"))
            .and_then(Value::as_array)
    })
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

fn rfc3339_datetime_field(value: &Value, fields: &[&str]) -> Option<DateTime<Utc>> {
    fields
        .iter()
        .find_map(|field| value.get(*field).and_then(Value::as_str))
        .and_then(parse_datetime)
}

fn parse_datetime(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|datetime| datetime.with_timezone(&Utc))
}

fn epoch_seconds_to_datetime(seconds: f64) -> Option<DateTime<Utc>> {
    if !seconds.is_finite() {
        return None;
    }

    let whole_seconds = seconds.trunc() as i64;
    let nanos = ((seconds.fract().abs() * 1_000_000_000.0).round() as u32).min(999_999_999);
    Utc.timestamp_opt(whole_seconds, nanos).single()
}

fn latest_message_time(messages: &[RawMessage]) -> Option<DateTime<Utc>> {
    messages
        .iter()
        .filter_map(|message| message.created_at)
        .max()
}

fn sort_messages(messages: &mut [RawMessage]) {
    messages.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.original_index.cmp(&right.original_index))
    });
}

fn reindex_messages(messages: &mut [RawMessage]) {
    for (index, message) in messages.iter_mut().enumerate() {
        message.original_index = index;
    }
}

fn normalize_role(role: &str) -> String {
    match role {
        "human" => "user".to_owned(),
        "bot" => "assistant".to_owned(),
        value => value.to_owned(),
    }
}

fn text_from_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.to_owned(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| string_field(item, &["text", "content"]).map(ToOwned::to_owned))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(value @ Value::Object(_)) => string_field(value, &["text", "content"])
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    }
}

fn clean_export_text(value: &str) -> String {
    html_fragment_to_text(value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HtmlContentCell {
    class: String,
    html: String,
}

fn outer_cell_blocks(contents: &str) -> Vec<&str> {
    let marker = "<div class=\"outer-cell";
    let mut blocks = Vec::new();
    let mut search_from = 0;

    while let Some(relative_start) = contents[search_from..].find(marker) {
        let start = search_from + relative_start;
        let next_search_from = start + marker.len();
        let end = contents[next_search_from..]
            .find(marker)
            .map(|relative_end| next_search_from + relative_end)
            .or_else(|| {
                contents[next_search_from..]
                    .find("</body>")
                    .map(|relative_end| next_search_from + relative_end)
            })
            .unwrap_or(contents.len());
        blocks.push(&contents[start..end]);
        search_from = end;
    }

    blocks
}

fn html_content_cells(block: &str) -> Vec<HtmlContentCell> {
    let marker = "<div class=\"";
    let mut cells = Vec::new();
    let mut search_from = 0;

    while let Some(relative_start) = block[search_from..].find(marker) {
        let start = search_from + relative_start;
        let class_start = start + marker.len();
        let Some(relative_class_end) = block[class_start..].find('"') else {
            break;
        };
        let class_end = class_start + relative_class_end;
        let class = &block[class_start..class_end];
        let Some(relative_tag_end) = block[class_end..].find('>') else {
            break;
        };
        let content_start = class_end + relative_tag_end + 1;
        let Some(relative_content_end) = block[content_start..].find("</div>") else {
            break;
        };
        let content_end = content_start + relative_content_end;

        if class.contains("content-cell") {
            cells.push(HtmlContentCell {
                class: class.to_owned(),
                html: block[content_start..content_end].to_owned(),
            });
        }

        search_from = content_end + "</div>".len();
    }

    cells
}

fn extract_html_title(block: &str) -> Option<&str> {
    let marker = "<p class=\"mdl-typography--title";
    let start = block.find(marker)?;
    let tag_end = block[start..].find('>')? + start + 1;
    let end = block[tag_end..].find("</p>")? + tag_end;
    Some(&block[tag_end..end])
}

fn first_href_containing(block: &str, needle: &str) -> Option<String> {
    let mut search_from = 0;

    while let Some(relative_start) = block[search_from..].find("href=\"") {
        let href_start = search_from + relative_start + "href=\"".len();
        let Some(relative_end) = block[href_start..].find('"') else {
            break;
        };
        let href = decode_html_entities(&block[href_start..href_start + relative_end]);
        if href.contains(needle) {
            return Some(href);
        }
        search_from = href_start + relative_end + 1;
    }

    None
}

fn title_from_text(text: &str) -> Option<String> {
    let raw_title = text.lines().find(|line| !line.trim().is_empty())?.trim();
    let truncated = raw_title.chars().take(120).collect::<String>();

    if truncated.chars().count() == raw_title.chars().count() {
        Some(truncated)
    } else {
        Some(format!("{truncated}..."))
    }
}

fn html_fragment_to_text(value: &str) -> String {
    let mut output = String::new();
    let mut rest = value;

    loop {
        let Some(tag_start) = rest.find('<') else {
            output.push_str(rest);
            break;
        };
        output.push_str(&rest[..tag_start]);

        let tag_tail = &rest[tag_start..];
        let Some(tag_end) = tag_tail.find('>') else {
            output.push_str(tag_tail);
            break;
        };
        append_html_tag_separator(&mut output, &tag_tail[1..tag_end]);
        rest = &tag_tail[tag_end + 1..];
    }

    normalize_export_text(&decode_html_entities(&output))
}

fn append_html_tag_separator(output: &mut String, tag: &str) {
    let normalized = tag
        .trim()
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_ascii_lowercase();

    match normalized.as_str() {
        "br" | "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "tr" | "ul"
        | "ol" | "pre" | "blockquote" => output.push('\n'),
        "td" | "th" => output.push('\t'),
        _ => {}
    }
}

fn decode_html_entities(value: &str) -> String {
    let mut output = String::new();
    let mut rest = value;

    while let Some(ampersand) = rest.find('&') {
        output.push_str(&rest[..ampersand]);
        let entity_tail = &rest[ampersand + 1..];
        let Some(semicolon) = entity_tail.find(';') else {
            output.push('&');
            rest = entity_tail;
            continue;
        };
        let entity = &entity_tail[..semicolon];

        if let Some(decoded) = decode_html_entity(entity) {
            output.push(decoded);
        } else {
            output.push('&');
            output.push_str(entity);
            output.push(';');
        }
        rest = &entity_tail[semicolon + 1..];
    }

    output.push_str(rest);
    output
}

fn decode_html_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" | "#39" => Some('\''),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "nbsp" => Some(' '),
        value if value.starts_with("#x") || value.starts_with("#X") => {
            u32::from_str_radix(&value[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        value if value.starts_with('#') => value[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

fn normalize_export_text(value: &str) -> String {
    value
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

fn stable_hash(value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in value.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

impl From<RawMessage> for OfficialImportMessage {
    fn from(message: RawMessage) -> Self {
        Self {
            role: message.role,
            message_index: message.original_index,
            text: message.text,
            created_at: message.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chatgpt_conversations_json() -> Result<()> {
        let parsed = parse_json_export(
            r#"
            [
              {
                "id": "abc-123",
                "title": "契約レビュー",
                "create_time": 1778889600.0,
                "update_time": 1778893200.0,
                "mapping": {
                  "node-2": {
                    "message": {
                      "author": { "role": "assistant" },
                      "create_time": 1778893200.0,
                      "content": { "parts": ["確認します"] }
                    }
                  },
                  "node-1": {
                    "message": {
                      "author": { "role": "user" },
                      "create_time": 1778889600.0,
                      "content": { "parts": ["契約書をレビューして"] }
                    }
                  }
                }
              }
            ]
            "#,
            "conversations.json",
        )?
        .unwrap();

        assert_eq!(parsed.files_processed, 1);
        assert_eq!(parsed.conversations.len(), 1);
        assert_eq!(parsed.conversations[0].id, "chatgpt:abc-123");
        assert_eq!(parsed.conversations[0].messages.len(), 2);
        assert_eq!(parsed.conversations[0].messages[0].role, "user");
        assert_eq!(parsed.conversations[0].messages[1].role, "assistant");
        Ok(())
    }

    #[test]
    fn parses_claude_export_json() -> Result<()> {
        let parsed = parse_json_export(
            r#"
            [
              {
                "uuid": "claude-1",
                "name": "要件定義",
                "created_at": "2026-05-15T00:00:00Z",
                "updated_at": "2026-05-15T01:00:00Z",
                "chat_messages": [
                  {
                    "sender": "human",
                    "text": "要件を整理して",
                    "created_at": "2026-05-15T00:00:00Z"
                  },
                  {
                    "sender": "assistant",
                    "text": "整理します",
                    "created_at": "2026-05-15T00:01:00Z"
                  }
                ]
              }
            ]
            "#,
            "conversations.json",
        )?
        .unwrap();

        assert_eq!(parsed.conversations[0].id, "claude:claude-1");
        assert_eq!(parsed.conversations[0].messages[0].role, "user");
        assert_eq!(parsed.conversations[0].messages[1].text, "整理します");
        Ok(())
    }

    #[test]
    fn parses_gemini_activity_json() -> Result<()> {
        let parsed = parse_json_export(
            r#"
            [
              {
                "header": "Gemini Apps",
                "title": "京都旅行の相談",
                "titleUrl": "https://gemini.google.com/app/abc",
                "time": "2026-05-15T00:00:00Z",
                "details": [{ "name": "旅程を作成" }]
              }
            ]
            "#,
            "My Activity.json",
        )?
        .unwrap();

        assert_eq!(parsed.conversations[0].id, "gemini:abc");
        assert_eq!(
            parsed.conversations[0].messages[0].text,
            "京都旅行の相談\nhttps://gemini.google.com/app/abc\n旅程を作成"
        );
        Ok(())
    }

    #[test]
    fn parses_gemini_takeout_html() {
        let parsed = parse_html_export(
            r#"
            <html>
              <body>
                <div class="outer-cell mdl-cell mdl-cell--12-col mdl-shadow--2dp">
                  <div class="mdl-grid">
                    <div class="header-cell mdl-cell mdl-cell--12-col">
                      <p class="mdl-typography--title">Gemini Apps</p>
                    </div>
                    <div class="content-cell mdl-cell mdl-cell--6-col mdl-typography--body-1">
                      京都旅行 &amp; 下調べ<br>
                      <a href="https://gemini.google.com/app/abc123?hl=ja">会話を開く</a>
                      <p>回答です</p>
                      <pre><code>let x = 1;</code></pre>
                    </div>
                    <div class="content-cell mdl-cell mdl-cell--6-col mdl-typography--body-1 mdl-typography--text-right"></div>
                    <div class="content-cell mdl-cell mdl-cell--12-col mdl-typography--caption">
                      <b>Products</b><br>Gemini Apps
                    </div>
                  </div>
                </div>
              </body>
            </html>
            "#,
        )
        .unwrap();

        assert_eq!(parsed.files_processed, 1);
        assert_eq!(parsed.conversations.len(), 1);
        assert_eq!(parsed.conversations[0].id, "gemini:abc123");
        assert_eq!(
            parsed.conversations[0].conversation_id.as_deref(),
            Some("abc123")
        );
        assert_eq!(
            parsed.conversations[0].canonical_url,
            "https://gemini.google.com/app/abc123"
        );
        assert_eq!(parsed.conversations[0].title, "京都旅行 & 下調べ");
        assert!(parsed.conversations[0].messages[0]
            .text
            .contains("回答です"));
        assert!(parsed.conversations[0].messages[0]
            .text
            .contains("let x = 1;"));
    }

    #[test]
    fn preview_summary_counts_non_empty_messages_without_importing() -> Result<()> {
        let parsed = ParsedOfficialExport {
            files_processed: 2,
            conversations: vec![OfficialImportConversation {
                id: "chatgpt:summary".to_owned(),
                service: Service::ChatGpt,
                conversation_id: Some("summary".to_owned()),
                title: "Summary".to_owned(),
                url: "https://chatgpt.com/c/summary".to_owned(),
                canonical_url: "https://chatgpt.com/c/summary".to_owned(),
                exported_at: Utc::now(),
                messages: vec![
                    OfficialImportMessage {
                        role: "user".to_owned(),
                        message_index: 0,
                        text: "本文".to_owned(),
                        created_at: None,
                    },
                    OfficialImportMessage {
                        role: "assistant".to_owned(),
                        message_index: 1,
                        text: "  ".to_owned(),
                        created_at: None,
                    },
                ],
            }],
        };

        let summary = summary_for_parsed_export(&parsed);

        assert_eq!(summary.files_processed, 2);
        assert_eq!(summary.conversations_imported, 1);
        assert_eq!(summary.messages_imported, 1);
        Ok(())
    }
}

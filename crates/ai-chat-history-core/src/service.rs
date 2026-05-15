use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Service {
    #[serde(rename = "chatgpt")]
    ChatGpt,
    #[serde(rename = "claude")]
    Claude,
    #[serde(rename = "gemini")]
    Gemini,
}

impl Service {
    pub fn as_str(self) -> &'static str {
        match self {
            Service::ChatGpt => "chatgpt",
            Service::Claude => "claude",
            Service::Gemini => "gemini",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Service::ChatGpt => "ChatGPT",
            Service::Claude => "Claude",
            Service::Gemini => "Gemini",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "chatgpt" => Some(Service::ChatGpt),
            "claude" => Some(Service::Claude),
            "gemini" => Some(Service::Gemini),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedUrl {
    pub service: Service,
    pub conversation_id: Option<String>,
    pub canonical_url: String,
}

pub fn classify_url(url: &str) -> Option<ClassifiedUrl> {
    let normalized = normalize_url(url);

    if let Some(id) = path_id_after(&normalized, "https://chatgpt.com/c/") {
        return Some(ClassifiedUrl {
            service: Service::ChatGpt,
            conversation_id: Some(id.to_owned()),
            canonical_url: format!("https://chatgpt.com/c/{id}"),
        });
    }

    if let Some(id) = path_id_after(&normalized, "https://chat.openai.com/c/") {
        return Some(ClassifiedUrl {
            service: Service::ChatGpt,
            conversation_id: Some(id.to_owned()),
            canonical_url: format!("https://chatgpt.com/c/{id}"),
        });
    }

    if let Some(id) = path_id_after(&normalized, "https://claude.ai/chat/") {
        return Some(ClassifiedUrl {
            service: Service::Claude,
            conversation_id: Some(id.to_owned()),
            canonical_url: format!("https://claude.ai/chat/{id}"),
        });
    }

    if let Some(id) = path_id_after(&normalized, "https://gemini.google.com/app/") {
        return Some(ClassifiedUrl {
            service: Service::Gemini,
            conversation_id: Some(id.to_owned()),
            canonical_url: format!("https://gemini.google.com/app/{id}"),
        });
    }

    if normalized == "https://gemini.google.com/app" {
        return Some(ClassifiedUrl {
            service: Service::Gemini,
            conversation_id: None,
            canonical_url: normalized,
        });
    }

    None
}

pub fn normalize_url(url: &str) -> String {
    let mut value = url.trim().to_owned();

    if let Some(hash_index) = value.find('#') {
        value.truncate(hash_index);
    }

    if let Some(query_index) = value.find('?') {
        value.truncate(query_index);
    }

    while value.ends_with('/') {
        value.pop();
    }

    value
}

fn path_id_after<'a>(url: &'a str, prefix: &str) -> Option<&'a str> {
    let tail = url.strip_prefix(prefix)?;
    let id = tail.split('/').next().unwrap_or_default();

    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_chatgpt_legacy_domain_to_canonical_url() {
        let classified = classify_url("https://chat.openai.com/c/abc-123?model=gpt-4").unwrap();

        assert_eq!(classified.service, Service::ChatGpt);
        assert_eq!(classified.conversation_id.as_deref(), Some("abc-123"));
        assert_eq!(classified.canonical_url, "https://chatgpt.com/c/abc-123");
    }

    #[test]
    fn classifies_gemini_app_without_conversation_id() {
        let classified = classify_url("https://gemini.google.com/app?hl=ja").unwrap();

        assert_eq!(classified.service, Service::Gemini);
        assert_eq!(classified.conversation_id, None);
        assert_eq!(classified.canonical_url, "https://gemini.google.com/app");
    }

    #[test]
    fn ignores_unrelated_urls() {
        assert!(classify_url("https://example.com/c/abc").is_none());
    }
}

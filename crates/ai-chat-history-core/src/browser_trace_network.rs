use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::Value;

use crate::service::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkReport {
    pub files_analyzed: usize,
    pub requests_analyzed: usize,
    pub candidates: Vec<BrowserTraceNetworkCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkCandidate {
    pub service: Service,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub status: Option<u16>,
    pub resource_type: Option<String>,
    pub mime_type: Option<String>,
    pub request_id: Option<String>,
    pub likelihood: String,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone)]
struct CandidateAccumulator {
    service: Service,
    method: String,
    url: String,
    host: String,
    path: String,
    status: Option<u16>,
    resource_type: Option<String>,
    mime_type: Option<String>,
    request_id: Option<String>,
}

pub fn analyze_browser_trace_network_path(path: &Path) -> Result<BrowserTraceNetworkReport> {
    if !path.exists() {
        bail!(
            "browser trace network path does not exist: {}",
            path.display()
        );
    }

    let files = collect_network_trace_files(path)?;
    if files.is_empty() {
        bail!(
            "browser trace network path contains no supported jsonl/ndjson files: {}",
            path.display()
        );
    }

    analyze_network_trace_files(&files)
}

fn analyze_network_trace_files(files: &[PathBuf]) -> Result<BrowserTraceNetworkReport> {
    let mut requests_analyzed = 0;
    let mut candidates: HashMap<String, CandidateAccumulator> = HashMap::new();

    for file in files {
        let input =
            fs::File::open(file).with_context(|| format!("failed to open {}", file.display()))?;
        for (line_index, line) in BufReader::new(input).lines().enumerate() {
            let line = line.with_context(|| {
                format!(
                    "failed to read line {} in {}",
                    line_index + 1,
                    file.display()
                )
            })?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            let value: Value = serde_json::from_str(trimmed).with_context(|| {
                format!(
                    "failed to parse JSON line {} in {}",
                    line_index + 1,
                    file.display()
                )
            })?;
            let method = value
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let params = value.get("params").unwrap_or(&Value::Null);

            if let Some(request) = params.get("request") {
                if let Some(url) = request.get("url").and_then(Value::as_str) {
                    requests_analyzed += 1;
                    if let Some(accumulator) = candidate_from_request(method, params, request, url)
                    {
                        let key = candidate_key(&accumulator);
                        candidates.entry(key).or_insert(accumulator);
                    }
                }
            }

            if let Some(response) = params.get("response") {
                if let Some(url) = response.get("url").and_then(Value::as_str) {
                    merge_response_candidate(method, params, response, url, &mut candidates);
                }
            }
        }
    }

    let mut candidates = candidates
        .into_values()
        .map(finalize_candidate)
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| {
        likelihood_rank(&a.likelihood)
            .cmp(&likelihood_rank(&b.likelihood))
            .then_with(|| a.service.as_str().cmp(b.service.as_str()))
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.method.cmp(&b.method))
    });

    Ok(BrowserTraceNetworkReport {
        files_analyzed: files.len(),
        requests_analyzed,
        candidates,
    })
}

fn collect_network_trace_files(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return if is_supported_trace_file(path) {
            Ok(vec![path.to_path_buf()])
        } else {
            Ok(Vec::new())
        };
    }

    let mut files = Vec::new();
    collect_network_trace_files_in_dir(path, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_network_trace_files_in_dir(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(path).with_context(|| format!("failed to read {}", path.display()))? {
        let entry = entry.with_context(|| format!("failed to read entry in {}", path.display()))?;
        let child = entry.path();
        if child.is_dir() {
            collect_network_trace_files_in_dir(&child, files)?;
        } else if is_supported_trace_file(&child) {
            files.push(child);
        }
    }

    Ok(())
}

fn is_supported_trace_file(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };

    matches!(
        file_name,
        "requests.jsonl"
            | "responses.jsonl"
            | "failed.jsonl"
            | "finished.jsonl"
            | "websocket.jsonl"
            | "raw.ndjson"
    )
}

fn candidate_from_request(
    method: &str,
    params: &Value,
    request: &Value,
    url: &str,
) -> Option<CandidateAccumulator> {
    let (service, host, path) = service_host_path(url)?;
    let request_method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_owned();
    let resource_type = params
        .get("type")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if !is_api_like(method, &path, resource_type.as_deref(), None) {
        return None;
    }

    Some(CandidateAccumulator {
        service,
        method: request_method,
        url: url.to_owned(),
        host,
        path,
        status: None,
        resource_type,
        mime_type: None,
        request_id: request_id(params),
    })
}

fn merge_response_candidate(
    method: &str,
    params: &Value,
    response: &Value,
    url: &str,
    candidates: &mut HashMap<String, CandidateAccumulator>,
) {
    let Some((service, host, path)) = service_host_path(url) else {
        return;
    };
    let mime_type = response
        .get("mimeType")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    if !is_api_like(method, &path, None, mime_type.as_deref()) {
        return;
    }

    let request_id = request_id(params);
    let key = request_id
        .as_ref()
        .map(|id| format!("id:{id}"))
        .unwrap_or_else(|| format!("url:{url}"));
    let status = response
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|status| u16::try_from(status).ok());

    candidates
        .entry(key)
        .and_modify(|candidate| {
            candidate.status = candidate.status.or(status);
            if candidate.mime_type.is_none() {
                candidate.mime_type = mime_type.clone();
            }
        })
        .or_insert_with(|| CandidateAccumulator {
            service,
            method: "GET".to_owned(),
            url: url.to_owned(),
            host,
            path,
            status,
            resource_type: None,
            mime_type,
            request_id,
        });
}

fn candidate_key(candidate: &CandidateAccumulator) -> String {
    candidate
        .request_id
        .as_ref()
        .map(|id| format!("id:{id}"))
        .unwrap_or_else(|| format!("{}:{}", candidate.method, candidate.url))
}

fn request_id(params: &Value) -> Option<String> {
    params
        .get("requestId")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn service_host_path(url: &str) -> Option<(Service, String, String)> {
    let (host, path) = host_path(url)?;
    let service = service_from_host(&host)?;
    Some((service, host, path))
}

fn host_path(url: &str) -> Option<(String, String)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let path = format!("/{}", tail.split(['?', '#']).next().unwrap_or_default());
    Some((host, path))
}

fn service_from_host(host: &str) -> Option<Service> {
    if host == "chatgpt.com" || host.ends_with(".chatgpt.com") || host == "chat.openai.com" {
        return Some(Service::ChatGpt);
    }
    if host == "claude.ai" || host.ends_with(".claude.ai") {
        return Some(Service::Claude);
    }
    if host == "gemini.google.com" || host == "bard.google.com" {
        return Some(Service::Gemini);
    }
    None
}

fn is_api_like(
    method: &str,
    path: &str,
    resource_type: Option<&str>,
    mime_type: Option<&str>,
) -> bool {
    if has_static_extension(path) {
        return false;
    }

    let path = path.to_ascii_lowercase();
    let resource_type = resource_type.unwrap_or_default().to_ascii_lowercase();
    let mime_type = mime_type.unwrap_or_default().to_ascii_lowercase();

    method.starts_with("Network.webSocket")
        || matches!(
            resource_type.as_str(),
            "fetch" | "xhr" | "websocket" | "eventsource"
        )
        || mime_type.contains("json")
        || mime_type.contains("event-stream")
        || path.contains("/backend-api/")
        || path.contains("/api/")
        || path.contains("/conversation")
        || path.contains("/conversations")
        || path.contains("/completion")
        || path.contains("/graphql")
        || path.contains("/rpc")
        || path.contains("/batchexecute")
        || path.contains("/_/")
}

fn has_static_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        ".js", ".css", ".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp", ".ico", ".woff", ".woff2",
        ".ttf", ".map", ".wasm",
    ]
    .iter()
    .any(|extension| lower.ends_with(extension))
}

fn finalize_candidate(candidate: CandidateAccumulator) -> BrowserTraceNetworkCandidate {
    let (likelihood, evidence) = classify_candidate(&candidate);
    BrowserTraceNetworkCandidate {
        service: candidate.service,
        method: candidate.method,
        url: candidate.url,
        host: candidate.host,
        path: candidate.path,
        status: candidate.status,
        resource_type: candidate.resource_type,
        mime_type: candidate.mime_type,
        request_id: candidate.request_id,
        likelihood,
        evidence,
    }
}

fn classify_candidate(candidate: &CandidateAccumulator) -> (String, Vec<String>) {
    let mut evidence = Vec::new();
    let path = candidate.path.to_ascii_lowercase();
    let mut likelihood = "other_api";

    if path.contains("/conversation/")
        || path.contains("/conversations/")
        || path.contains("chat_conversations/")
    {
        evidence.push("conversation path".to_owned());
        likelihood = "conversation_detail";
    }
    if path.contains("conversations")
        || path.contains("history")
        || path.contains("recent")
        || path.contains("recents")
    {
        evidence.push("history/list path".to_owned());
        if likelihood != "conversation_detail" {
            likelihood = "history_list";
        }
    }
    if path.contains("completion") || path.contains("stream") {
        evidence.push("stream/completion path".to_owned());
        likelihood = "stream";
    }
    if matches!(
        candidate.resource_type.as_deref(),
        Some("Fetch" | "XHR" | "WebSocket" | "EventSource")
    ) {
        evidence.push("browser network API resource".to_owned());
    }
    if let Some(mime_type) = &candidate.mime_type {
        if mime_type.contains("json") || mime_type.contains("event-stream") {
            evidence.push(format!("response mime {mime_type}"));
        }
    }
    if evidence.is_empty() {
        evidence.push("same-service non-static request".to_owned());
    }

    (likelihood.to_owned(), evidence)
}

fn likelihood_rank(value: &str) -> u8 {
    match value {
        "history_list" => 0,
        "conversation_detail" => 1,
        "stream" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_browser_trace_network_requests_and_responses() -> Result<()> {
        let root = temp_path("network-report");
        let network_dir = root.join("cdp").join("network");
        fs::create_dir_all(&network_dir)?;
        fs::write(
            network_dir.join("requests.jsonl"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"1","type":"Fetch","request":{"method":"GET","url":"https://chatgpt.com/backend-api/conversations?offset=0"}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"2","type":"Script","request":{"method":"GET","url":"https://chatgpt.com/assets/app.js"}}}"#
                + "\n",
        )?;
        fs::write(
            network_dir.join("responses.jsonl"),
            r#"{"method":"Network.responseReceived","params":{"requestId":"1","response":{"url":"https://chatgpt.com/backend-api/conversations?offset=0","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.files_analyzed, 2);
        assert_eq!(report.requests_analyzed, 2);
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].service, Service::ChatGpt);
        assert_eq!(report.candidates[0].status, Some(200));
        assert_eq!(report.candidates[0].likelihood, "history_list");
        assert!(report.candidates[0]
            .evidence
            .contains(&"history/list path".to_owned()));

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn supports_raw_ndjson_firehose() -> Result<()> {
        let root = temp_path("raw-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"claude-1","type":"XHR","request":{"method":"POST","url":"https://claude.ai/api/organizations/abc/chat_conversations/def"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.files_analyzed, 1);
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].service, Service::Claude);
        assert_eq!(report.candidates[0].likelihood, "conversation_detail");

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    fn temp_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ai-chat-history-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
}

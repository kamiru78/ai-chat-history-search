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
    pub service_summaries: Vec<BrowserTraceNetworkServiceSummary>,
    pub service_observations: Vec<BrowserTraceNetworkServiceObservation>,
    pub observation_markdown: String,
    pub policy_buckets: Vec<BrowserTraceNetworkBucket>,
    pub candidates: Vec<BrowserTraceNetworkCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkServiceSummary {
    pub service: Service,
    pub candidates: usize,
    pub history_list_candidates: usize,
    pub conversation_detail_candidates: usize,
    pub stream_candidates: usize,
    pub browser_session_only_candidates: usize,
    pub investigate_before_use_candidates: usize,
    pub do_not_call_directly_candidates: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkServiceObservation {
    pub service: Service,
    pub history_list: Option<BrowserTraceNetworkEndpointObservation>,
    pub conversation_detail: Option<BrowserTraceNetworkEndpointObservation>,
    pub generation_stream: Option<BrowserTraceNetworkEndpointObservation>,
    pub auth_indicators: Vec<String>,
    pub pagination_indicators: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkEndpointObservation {
    pub method: String,
    pub endpoint_template: String,
    pub transport: String,
    pub api_family: String,
    pub direct_call_risk: String,
    pub integration_policy: String,
    pub auth_indicators: Vec<String>,
    pub pagination_indicators: Vec<String>,
    pub request_shape: Vec<String>,
    pub status: Option<u16>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkBucket {
    pub label: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserTraceNetworkCandidate {
    pub service: Service,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub endpoint_template: String,
    pub status: Option<u16>,
    pub transport: String,
    pub api_family: String,
    pub resource_type: Option<String>,
    pub mime_type: Option<String>,
    pub request_id: Option<String>,
    pub auth_indicators: Vec<String>,
    pub pagination_indicators: Vec<String>,
    pub request_shape: Vec<String>,
    pub direct_call_risk: String,
    pub integration_policy: String,
    pub policy_reasons: Vec<String>,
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
    endpoint_template: String,
    status: Option<u16>,
    transport: String,
    api_family: String,
    resource_type: Option<String>,
    mime_type: Option<String>,
    request_id: Option<String>,
    header_names: Vec<String>,
    query_names: Vec<String>,
    request_shape: Vec<String>,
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

    let service_summaries = service_summaries(&candidates);
    let service_observations = service_observations(&candidates);
    let policy_buckets = policy_buckets(&candidates);
    let observation_markdown = observation_markdown(
        files.len(),
        requests_analyzed,
        &service_summaries,
        &service_observations,
        &policy_buckets,
    );

    Ok(BrowserTraceNetworkReport {
        files_analyzed: files.len(),
        requests_analyzed,
        service_summaries,
        service_observations,
        observation_markdown,
        policy_buckets,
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
    let endpoint_template = endpoint_template(url);
    let request_method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_owned();
    let resource_type = params
        .get("type")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let header_names = header_names(request.get("headers"));
    let request_shape = request_shape(request, &path);
    if !is_api_like(method, &path, resource_type.as_deref(), None) {
        return None;
    }

    Some(CandidateAccumulator {
        service,
        method: request_method,
        url: url.to_owned(),
        host,
        path,
        endpoint_template,
        status: None,
        transport: transport(method, resource_type.as_deref(), None),
        api_family: api_family(method, url, None),
        resource_type,
        mime_type: None,
        request_id: request_id(params),
        header_names,
        query_names: query_names(url),
        request_shape,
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
    let endpoint_template = endpoint_template(url);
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
            candidate.transport = transport(
                method,
                candidate.resource_type.as_deref(),
                mime_type.as_deref(),
            );
            candidate.api_family = api_family(method, url, mime_type.as_deref());
        })
        .or_insert_with(|| CandidateAccumulator {
            service,
            method: "GET".to_owned(),
            url: url.to_owned(),
            host,
            path,
            endpoint_template,
            status,
            transport: transport(method, None, mime_type.as_deref()),
            api_family: api_family(method, url, mime_type.as_deref()),
            resource_type: None,
            mime_type,
            request_id,
            header_names: Vec::new(),
            query_names: query_names(url),
            request_shape: Vec::new(),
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

fn query_names(url: &str) -> Vec<String> {
    let Some(query) = url.split_once('?').map(|(_, query)| query) else {
        return Vec::new();
    };

    query
        .split('&')
        .filter_map(|pair| pair.split_once('=').map(|(name, _)| name).or(Some(pair)))
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .fold(Vec::new(), |mut names, name| {
            if !names.contains(&name) {
                names.push(name);
            }
            names
        })
}

fn header_names(headers: Option<&Value>) -> Vec<String> {
    let Some(Value::Object(headers)) = headers else {
        return Vec::new();
    };

    headers
        .keys()
        .map(|name| name.to_ascii_lowercase())
        .fold(Vec::new(), |mut names, name| {
            if !names.contains(&name) {
                names.push(name);
            }
            names
        })
}

fn request_shape(request: &Value, path: &str) -> Vec<String> {
    let mut shape = Vec::new();

    if let Some(post_data) = request.get("postData").and_then(Value::as_str) {
        let lower = post_data.to_ascii_lowercase();
        if lower.contains("operationname") || lower.contains("query") && lower.contains("variables")
        {
            shape.push("graphql_body".to_owned());
        } else if lower.trim_start().starts_with('{') || lower.trim_start().starts_with('[') {
            shape.push("json_body".to_owned());
        } else if lower.contains("=") && lower.contains("&") {
            shape.push("form_body".to_owned());
        } else {
            shape.push("opaque_body".to_owned());
        }
    }

    let lower_path = path.to_ascii_lowercase();
    if lower_path.contains("/graphql") {
        shape.push("graphql_endpoint".to_owned());
    }
    if lower_path.contains("/batchexecute") || lower_path.contains("/rpc") {
        shape.push("rpc_endpoint".to_owned());
    }

    shape.sort();
    shape.dedup();
    shape
}

fn endpoint_template(url: &str) -> String {
    let Some((host, path)) = host_path(url) else {
        return url.to_owned();
    };
    let path = path
        .split('/')
        .map(|segment| {
            if segment.is_empty() {
                String::new()
            } else if looks_like_identifier(segment) {
                "{id}".to_owned()
            } else {
                segment.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/");
    let query_parts = query_template_parts(url);

    if query_parts.is_empty() {
        format!("https://{host}{path}")
    } else {
        format!("https://{host}{path}?{}", query_parts.join("&"))
    }
}

fn query_template_parts(url: &str) -> Vec<String> {
    let Some(query) = url.split_once('?').map(|(_, query)| query) else {
        return Vec::new();
    };

    query
        .split('&')
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                return None;
            }

            if name == "rpcids" {
                let rpcids = template_safe_query_value(value);
                if !rpcids.is_empty() {
                    return Some(format!("{name}={rpcids}"));
                }
            }

            Some(name)
        })
        .fold(Vec::new(), |mut parts, part| {
            if !parts.contains(&part) {
                parts.push(part);
            }
            parts
        })
}

fn template_safe_query_value(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | ',')
        })
        .collect()
}

fn looks_like_identifier(segment: &str) -> bool {
    let stripped = segment.trim();
    if stripped.len() < 8 {
        return false;
    }

    let hexish = stripped
        .chars()
        .all(|character| character.is_ascii_hexdigit() || character == '-');
    let opaque = stripped
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'));

    hexish
        || opaque
            && !stripped.contains('_')
            && stripped.chars().any(|character| character.is_ascii_digit())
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
    let auth_indicators = auth_indicators(&candidate.header_names);
    let pagination_indicators = pagination_indicators(&candidate.query_names, &candidate.path);
    let direct_call_risk = direct_call_risk(&auth_indicators, &candidate.api_family);
    let (integration_policy, policy_reasons) = integration_policy(
        &likelihood,
        &direct_call_risk,
        &candidate.api_family,
        &candidate.path,
    );
    BrowserTraceNetworkCandidate {
        service: candidate.service,
        method: candidate.method,
        url: candidate.url,
        host: candidate.host,
        path: candidate.path,
        endpoint_template: candidate.endpoint_template,
        status: candidate.status,
        transport: candidate.transport,
        api_family: candidate.api_family,
        resource_type: candidate.resource_type,
        mime_type: candidate.mime_type,
        request_id: candidate.request_id,
        auth_indicators,
        pagination_indicators,
        request_shape: candidate.request_shape,
        direct_call_risk,
        integration_policy,
        policy_reasons,
        likelihood,
        evidence,
    }
}

fn policy_buckets(candidates: &[BrowserTraceNetworkCandidate]) -> Vec<BrowserTraceNetworkBucket> {
    let mut buckets: HashMap<String, usize> = HashMap::new();
    for candidate in candidates {
        *buckets
            .entry(candidate.integration_policy.clone())
            .or_insert(0) += 1;
    }

    let mut buckets = buckets
        .into_iter()
        .map(|(label, count)| BrowserTraceNetworkBucket { label, count })
        .collect::<Vec<_>>();
    buckets.sort_by(|a, b| {
        policy_rank(&a.label)
            .cmp(&policy_rank(&b.label))
            .then_with(|| a.label.cmp(&b.label))
    });
    buckets
}

fn service_summaries(
    candidates: &[BrowserTraceNetworkCandidate],
) -> Vec<BrowserTraceNetworkServiceSummary> {
    [Service::ChatGpt, Service::Claude, Service::Gemini]
        .into_iter()
        .filter_map(|service| {
            let service_candidates = candidates
                .iter()
                .filter(|candidate| candidate.service == service)
                .collect::<Vec<_>>();
            if service_candidates.is_empty() {
                return None;
            }

            Some(BrowserTraceNetworkServiceSummary {
                service,
                candidates: service_candidates.len(),
                history_list_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.likelihood == "history_list")
                    .count(),
                conversation_detail_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.likelihood == "conversation_detail")
                    .count(),
                stream_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.likelihood == "stream")
                    .count(),
                browser_session_only_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.integration_policy == "browser_session_only")
                    .count(),
                investigate_before_use_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.integration_policy == "investigate_before_use")
                    .count(),
                do_not_call_directly_candidates: service_candidates
                    .iter()
                    .filter(|candidate| candidate.integration_policy == "do_not_call_directly")
                    .count(),
            })
        })
        .collect()
}

fn service_observations(
    candidates: &[BrowserTraceNetworkCandidate],
) -> Vec<BrowserTraceNetworkServiceObservation> {
    [Service::ChatGpt, Service::Claude, Service::Gemini]
        .into_iter()
        .filter_map(|service| {
            let service_candidates = candidates
                .iter()
                .filter(|candidate| candidate.service == service)
                .collect::<Vec<_>>();
            if service_candidates.is_empty() {
                return None;
            }

            let history_list = endpoint_observation_for(&service_candidates, "history_list");
            let conversation_detail =
                endpoint_observation_for(&service_candidates, "conversation_detail");
            let generation_stream = endpoint_observation_for(&service_candidates, "stream");
            let auth_indicators = merged_candidate_values(&service_candidates, |candidate| {
                &candidate.auth_indicators
            });
            let pagination_indicators = merged_candidate_values(&service_candidates, |candidate| {
                &candidate.pagination_indicators
            });
            let notes = observation_notes(
                &service_candidates,
                history_list.as_ref(),
                conversation_detail.as_ref(),
                generation_stream.as_ref(),
                &auth_indicators,
            );

            Some(BrowserTraceNetworkServiceObservation {
                service,
                history_list,
                conversation_detail,
                generation_stream,
                auth_indicators,
                pagination_indicators,
                notes,
            })
        })
        .collect()
}

fn endpoint_observation_for(
    candidates: &[&BrowserTraceNetworkCandidate],
    likelihood: &str,
) -> Option<BrowserTraceNetworkEndpointObservation> {
    let candidate = candidates
        .iter()
        .copied()
        .filter(|candidate| candidate.likelihood == likelihood)
        .min_by(|a, b| {
            endpoint_observation_rank(a)
                .cmp(&endpoint_observation_rank(b))
                .then_with(|| a.endpoint_template.cmp(&b.endpoint_template))
                .then_with(|| a.method.cmp(&b.method))
        })?;

    Some(BrowserTraceNetworkEndpointObservation {
        method: candidate.method.clone(),
        endpoint_template: candidate.endpoint_template.clone(),
        transport: candidate.transport.clone(),
        api_family: candidate.api_family.clone(),
        direct_call_risk: candidate.direct_call_risk.clone(),
        integration_policy: candidate.integration_policy.clone(),
        auth_indicators: candidate.auth_indicators.clone(),
        pagination_indicators: candidate.pagination_indicators.clone(),
        request_shape: candidate.request_shape.clone(),
        status: candidate.status,
        mime_type: candidate.mime_type.clone(),
    })
}

fn endpoint_observation_rank(candidate: &BrowserTraceNetworkCandidate) -> (u8, u8, u8) {
    (
        if matches!(candidate.status, Some(200..=299)) {
            0
        } else {
            1
        },
        if candidate.auth_indicators.is_empty() {
            1
        } else {
            0
        },
        if candidate.pagination_indicators.is_empty() {
            1
        } else {
            0
        },
    )
}

fn merged_candidate_values(
    candidates: &[&BrowserTraceNetworkCandidate],
    values: impl Fn(&BrowserTraceNetworkCandidate) -> &[String],
) -> Vec<String> {
    let mut merged = Vec::new();
    for candidate in candidates {
        for value in values(candidate) {
            if !merged.contains(value) {
                merged.push(value.clone());
            }
        }
    }
    merged
}

fn observation_notes(
    candidates: &[&BrowserTraceNetworkCandidate],
    history_list: Option<&BrowserTraceNetworkEndpointObservation>,
    conversation_detail: Option<&BrowserTraceNetworkEndpointObservation>,
    generation_stream: Option<&BrowserTraceNetworkEndpointObservation>,
    auth_indicators: &[String],
) -> Vec<String> {
    let mut notes = Vec::new();
    if history_list.is_none() {
        notes.push("history_list_not_observed".to_owned());
    }
    if conversation_detail.is_none() {
        notes.push("conversation_detail_not_observed".to_owned());
    }
    if generation_stream.is_some()
        || candidates
            .iter()
            .any(|candidate| candidate.likelihood == "stream")
    {
        notes.push("generation_or_streaming_endpoint_present".to_owned());
    }
    if candidates
        .iter()
        .any(|candidate| candidate.likelihood == "side_effect")
    {
        notes.push("side_effect_endpoint_present".to_owned());
    }
    if auth_indicators.is_empty() {
        notes.push("auth_not_observed".to_owned());
    }
    notes
}

fn observation_markdown(
    files_analyzed: usize,
    requests_analyzed: usize,
    service_summaries: &[BrowserTraceNetworkServiceSummary],
    service_observations: &[BrowserTraceNetworkServiceObservation],
    policy_buckets: &[BrowserTraceNetworkBucket],
) -> String {
    let mut output = String::new();
    output.push_str("# Browser Trace Network Observation\n\n");
    output.push_str(&format!("- files_analyzed: {files_analyzed}\n"));
    output.push_str(&format!("- requests_analyzed: {requests_analyzed}\n"));
    output.push_str(&format!(
        "- policy_buckets: {}\n",
        format_bucket_values(policy_buckets)
    ));

    for observation in service_observations {
        output.push_str(&format!("\n## {}\n\n", observation.service.display_name()));
        if let Some(summary) = service_summaries
            .iter()
            .find(|summary| summary.service == observation.service)
        {
            output.push_str(&format!(
                "- candidates: total={}, history_list={}, conversation_detail={}, generation_stream={}\n",
                summary.candidates,
                summary.history_list_candidates,
                summary.conversation_detail_candidates,
                summary.stream_candidates
            ));
            output.push_str(&format!(
                "- policies: browser_session_only={}, investigate_before_use={}, do_not_call_directly={}\n",
                summary.browser_session_only_candidates,
                summary.investigate_before_use_candidates,
                summary.do_not_call_directly_candidates
            ));
        }
        output.push_str(&format!(
            "- auth: {}\n",
            format_observation_values(&observation.auth_indicators)
        ));
        output.push_str(&format!(
            "- pagination: {}\n",
            format_observation_values(&observation.pagination_indicators)
        ));
        output.push_str(&format!(
            "- notes: {}\n",
            format_observation_values(&observation.notes)
        ));
        push_endpoint_markdown(
            &mut output,
            "history_list",
            observation.history_list.as_ref(),
        );
        push_endpoint_markdown(
            &mut output,
            "conversation_detail",
            observation.conversation_detail.as_ref(),
        );
        push_endpoint_markdown(
            &mut output,
            "generation_stream",
            observation.generation_stream.as_ref(),
        );
    }

    output
}

fn push_endpoint_markdown(
    output: &mut String,
    label: &str,
    endpoint: Option<&BrowserTraceNetworkEndpointObservation>,
) {
    let Some(endpoint) = endpoint else {
        output.push_str(&format!("- {label}: not_observed\n"));
        return;
    };

    let status = endpoint
        .status
        .map(|status| status.to_string())
        .unwrap_or_else(|| "unknown".to_owned());
    let mime_type = endpoint.mime_type.as_deref().unwrap_or("unknown");
    output.push_str(&format!(
        "- {label}: {} `{}` (transport={}, api_family={}, policy={}, risk={}, status={}, mime={}, pagination={}, request_shape={})\n",
        endpoint.method,
        markdown_code(&endpoint.endpoint_template),
        endpoint.transport,
        endpoint.api_family,
        endpoint.integration_policy,
        endpoint.direct_call_risk,
        status,
        mime_type,
        format_observation_values(&endpoint.pagination_indicators),
        format_observation_values(&endpoint.request_shape)
    ));
}

fn format_bucket_values(buckets: &[BrowserTraceNetworkBucket]) -> String {
    if buckets.is_empty() {
        return "none".to_owned();
    }

    buckets
        .iter()
        .map(|bucket| format!("{}={}", bucket.label, bucket.count))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_observation_values(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(", ")
    }
}

fn markdown_code(value: &str) -> String {
    value.replace('`', "\\`")
}

fn transport(method: &str, resource_type: Option<&str>, mime_type: Option<&str>) -> String {
    let resource_type = resource_type.unwrap_or_default();
    let mime_type = mime_type.unwrap_or_default();

    if method.starts_with("Network.webSocket") || resource_type == "WebSocket" {
        "websocket".to_owned()
    } else if resource_type == "EventSource" || mime_type.contains("event-stream") {
        "sse".to_owned()
    } else if resource_type == "XHR" {
        "xhr".to_owned()
    } else if resource_type == "Fetch" {
        "fetch".to_owned()
    } else {
        "http".to_owned()
    }
}

fn api_family(method: &str, url: &str, mime_type: Option<&str>) -> String {
    let lower_url = url.to_ascii_lowercase();
    let mime_type = mime_type.unwrap_or_default().to_ascii_lowercase();

    if method.starts_with("Network.webSocket") {
        "websocket".to_owned()
    } else if mime_type.contains("event-stream") {
        "streaming_http".to_owned()
    } else if lower_url.contains("/graphql") {
        "graphql".to_owned()
    } else if lower_url.contains("/batchexecute") || lower_url.contains("/rpc") {
        "rpc".to_owned()
    } else {
        "rest".to_owned()
    }
}

fn auth_indicators(header_names: &[String]) -> Vec<String> {
    let mut indicators = Vec::new();
    for name in header_names {
        let indicator = match name.as_str() {
            "authorization" => Some("authorization_header"),
            "cookie" => Some("cookie_header"),
            "x-csrf-token" | "x-xsrf-token" | "csrf-token" => Some("csrf_header"),
            "x-openai-assistant-app-id"
            | "openai-sentinel-chat-requirements-token"
            | "oai-session-id"
            | "oai-device-id" => Some("service_session_header"),
            _ if name.contains("csrf") || name.contains("xsrf") => Some("csrf_header"),
            _ if name.contains("token") => Some("token_header"),
            _ => None,
        };

        if let Some(indicator) = indicator {
            let indicator = indicator.to_owned();
            if !indicators.contains(&indicator) {
                indicators.push(indicator);
            }
        }
    }

    indicators
}

fn pagination_indicators(query_names: &[String], path: &str) -> Vec<String> {
    let mut indicators = Vec::new();
    for name in query_names {
        let indicator = match name.as_str() {
            "after" | "before" | "cursor" | "next" | "page_token" | "continue" => {
                Some(format!("cursor:{name}"))
            }
            "offset" | "start" => Some(format!("offset:{name}")),
            "limit" | "size" | "page_size" | "count" => Some(format!("limit:{name}")),
            "page" => Some("page:page".to_owned()),
            _ => None,
        };

        if let Some(indicator) = indicator {
            if !indicators.contains(&indicator) {
                indicators.push(indicator);
            }
        }
    }

    if path.to_ascii_lowercase().contains("pagination") {
        indicators.push("path:pagination".to_owned());
    }

    indicators
}

fn direct_call_risk(auth_indicators: &[String], api_family: &str) -> String {
    if auth_indicators.is_empty() {
        "unknown_no_auth_seen".to_owned()
    } else if api_family == "websocket" {
        "session_bound_stream".to_owned()
    } else {
        "session_bound_auth".to_owned()
    }
}

fn integration_policy(
    likelihood: &str,
    direct_call_risk: &str,
    api_family: &str,
    path: &str,
) -> (String, Vec<String>) {
    let mut reasons = Vec::new();
    let path = path.to_ascii_lowercase();

    if likelihood == "side_effect" {
        reasons.push("side_effect_endpoint".to_owned());
        if direct_call_risk != "unknown_no_auth_seen" {
            reasons.push(direct_call_risk.to_owned());
        }
        return ("do_not_call_directly".to_owned(), reasons);
    }

    if likelihood == "stream" || api_family == "websocket" || api_family == "streaming_http" {
        reasons.push("generation_or_streaming_endpoint".to_owned());
        if direct_call_risk != "unknown_no_auth_seen" {
            reasons.push(direct_call_risk.to_owned());
        }
        return ("do_not_call_directly".to_owned(), reasons);
    }

    if direct_call_risk == "session_bound_auth" {
        reasons.push("requires_user_web_session".to_owned());
        if path.contains("/backend-api/") || path.contains("/api/") || path.contains("/_/") {
            reasons.push("web_ui_internal_path".to_owned());
        }
        return ("browser_session_only".to_owned(), reasons);
    }

    if direct_call_risk == "session_bound_stream" {
        reasons.push("requires_user_web_session".to_owned());
        reasons.push("streaming_endpoint".to_owned());
        return ("do_not_call_directly".to_owned(), reasons);
    }

    if path.contains("/backend-api/") || path.contains("/api/") || path.contains("/_/") {
        reasons.push("web_ui_internal_path".to_owned());
        reasons.push("auth_not_observed_in_trace".to_owned());
        return ("investigate_before_use".to_owned(), reasons);
    }

    reasons.push("auth_not_observed_in_trace".to_owned());
    ("investigate_before_use".to_owned(), reasons)
}

fn policy_rank(value: &str) -> u8 {
    match value {
        "browser_session_only" => 0,
        "investigate_before_use" => 1,
        "do_not_call_directly" => 2,
        _ => 3,
    }
}

fn classify_candidate(candidate: &CandidateAccumulator) -> (String, Vec<String>) {
    let mut evidence = Vec::new();
    let path = candidate.path.to_ascii_lowercase();
    let mut likelihood = "other_api";

    if path.contains("completion") || path.contains("stream") {
        evidence.push("stream/completion path".to_owned());
        likelihood = "stream";
    }
    if candidate.api_family == "streaming_http"
        || candidate.api_family == "websocket"
        || candidate.transport == "sse"
    {
        evidence.push("streaming transport".to_owned());
        likelihood = "stream";
    }
    if likelihood != "stream" {
        if is_known_side_effect_endpoint(candidate, &path) {
            evidence.push("side-effect endpoint".to_owned());
            likelihood = "side_effect";
        } else if is_known_conversation_detail(candidate, &path) {
            evidence.push("conversation detail endpoint".to_owned());
            likelihood = "conversation_detail";
        } else if is_known_history_list(candidate, &path) {
            evidence.push("history/list endpoint".to_owned());
            evidence.push("history/list path".to_owned());
            likelihood = "history_list";
        } else {
            if !is_known_conversation_utility(candidate, &path)
                && (path.contains("/conversation/")
                    || path.contains("/conversations/")
                    || path.contains("chat_conversations/"))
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
        }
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

fn is_known_side_effect_endpoint(candidate: &CandidateAccumulator, path: &str) -> bool {
    if matches!(candidate.method.as_str(), "DELETE" | "PATCH" | "PUT") {
        return true;
    }

    match candidate.service {
        Service::ChatGpt => {
            if candidate.method == "POST"
                && matches!(
                    path,
                    "/backend-api/conversation" | "/backend-api/conversation/init"
                )
            {
                return true;
            }

            candidate.method != "GET"
                && [
                    "/share",
                    "/settings",
                    "/delete",
                    "/archive",
                    "/gen_title",
                    "/feedback",
                    "/user_system_messages",
                ]
                .iter()
                .any(|marker| path.contains(marker))
        }
        Service::Claude => {
            candidate.method != "GET"
                && ["/completion", "/delete", "/rename", "/settings", "/share"]
                    .iter()
                    .any(|marker| path.contains(marker))
        }
        Service::Gemini => candidate.method != "GET" && path.contains("streamgenerate"),
    }
}

fn is_known_conversation_detail(candidate: &CandidateAccumulator, path: &str) -> bool {
    match candidate.service {
        Service::ChatGpt => {
            let Some(suffix) = path.strip_prefix("/backend-api/conversation/") else {
                return false;
            };
            candidate.method == "GET"
                && !suffix.is_empty()
                && suffix != "init"
                && !suffix.contains('/')
        }
        Service::Claude => {
            let Some((_, suffix)) = path.split_once("/chat_conversations/") else {
                return false;
            };
            candidate.method == "GET"
                && !suffix.is_empty()
                && !suffix.contains('/')
                && !path.contains("chat_conversations_v2")
        }
        Service::Gemini => {
            path == "/_/bardchatui/data/batchexecute"
                && query_value(&candidate.url, "rpcids")
                    .as_deref()
                    .is_some_and(|rpcids| rpcids == "hNvQHb")
        }
    }
}

fn is_known_history_list(candidate: &CandidateAccumulator, path: &str) -> bool {
    match candidate.service {
        Service::ChatGpt => {
            path == "/backend-api/conversations"
                || path.starts_with("/backend-api/gizmos/") && path.ends_with("/conversations")
        }
        Service::Claude => path.contains("/chat_conversations_v2"),
        Service::Gemini => {
            path == "/_/bardchatui/data/batchexecute"
                && query_value(&candidate.url, "rpcids")
                    .as_deref()
                    .is_some_and(|rpcids| rpcids == "MaZiqc")
        }
    }
}

fn is_known_conversation_utility(candidate: &CandidateAccumulator, path: &str) -> bool {
    match candidate.service {
        Service::ChatGpt => {
            path == "/backend-api/conversation/init"
                || path.starts_with("/backend-api/conversation/")
                    && (path.ends_with("/textdocs") || path.ends_with("/stream_status"))
        }
        Service::Claude => {
            let Some((_, suffix)) = path.split_once("/chat_conversations/") else {
                return false;
            };
            suffix.contains('/') || matches!(suffix, "title" | "completion")
        }
        Service::Gemini => false,
    }
}

fn query_value(url: &str, target_name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name.eq_ignore_ascii_case(target_name) {
            return Some(value.to_owned());
        }
    }
    None
}

fn likelihood_rank(value: &str) -> u8 {
    match value {
        "history_list" => 0,
        "conversation_detail" => 1,
        "stream" => 2,
        "side_effect" => 3,
        _ => 4,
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
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"1","type":"Fetch","request":{"method":"GET","url":"https://chatgpt.com/backend-api/conversations?offset=0&limit=20","headers":{"Cookie":"redacted","Authorization":"Bearer redacted"}}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"2","type":"Script","request":{"method":"GET","url":"https://chatgpt.com/assets/app.js"}}}"#
                + "\n",
        )?;
        fs::write(
            network_dir.join("responses.jsonl"),
            r#"{"method":"Network.responseReceived","params":{"requestId":"1","response":{"url":"https://chatgpt.com/backend-api/conversations?offset=0&limit=20","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.files_analyzed, 2);
        assert_eq!(report.requests_analyzed, 2);
        assert_eq!(report.service_observations.len(), 1);
        assert_eq!(report.service_observations[0].service, Service::ChatGpt);
        assert_eq!(
            report.service_observations[0]
                .history_list
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://chatgpt.com/backend-api/conversations?offset&limit")
        );
        assert!(report.service_observations[0].conversation_detail.is_none());
        assert_eq!(
            report.service_observations[0].auth_indicators,
            vec!["authorization_header", "cookie_header"]
        );
        assert_eq!(
            report.service_observations[0].pagination_indicators,
            vec!["offset:offset", "limit:limit"]
        );
        assert!(report.service_observations[0]
            .notes
            .contains(&"conversation_detail_not_observed".to_owned()));
        assert!(report
            .observation_markdown
            .contains("# Browser Trace Network Observation"));
        assert!(report
            .observation_markdown
            .contains("- policy_buckets: browser_session_only=1"));
        assert!(report.observation_markdown.contains(
            "- history_list: GET `https://chatgpt.com/backend-api/conversations?offset&limit`"
        ));
        assert!(report
            .observation_markdown
            .contains("- conversation_detail: not_observed"));
        assert_eq!(
            report.service_summaries,
            vec![BrowserTraceNetworkServiceSummary {
                service: Service::ChatGpt,
                candidates: 1,
                history_list_candidates: 1,
                conversation_detail_candidates: 0,
                stream_candidates: 0,
                browser_session_only_candidates: 1,
                investigate_before_use_candidates: 0,
                do_not_call_directly_candidates: 0,
            }]
        );
        assert_eq!(
            report.policy_buckets,
            vec![BrowserTraceNetworkBucket {
                label: "browser_session_only".to_owned(),
                count: 1
            }]
        );
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].service, Service::ChatGpt);
        assert_eq!(report.candidates[0].status, Some(200));
        assert_eq!(report.candidates[0].likelihood, "history_list");
        assert_eq!(report.candidates[0].transport, "fetch");
        assert_eq!(report.candidates[0].api_family, "rest");
        assert_eq!(
            report.candidates[0].endpoint_template,
            "https://chatgpt.com/backend-api/conversations?offset&limit"
        );
        assert_eq!(
            report.candidates[0].auth_indicators,
            vec!["authorization_header", "cookie_header"]
        );
        assert_eq!(
            report.candidates[0].pagination_indicators,
            vec!["offset:offset", "limit:limit"]
        );
        assert_eq!(report.candidates[0].direct_call_risk, "session_bound_auth");
        assert_eq!(
            report.candidates[0].integration_policy,
            "browser_session_only"
        );
        assert_eq!(
            report.candidates[0].policy_reasons,
            vec!["requires_user_web_session", "web_ui_internal_path"]
        );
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
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"claude-1","type":"XHR","request":{"method":"POST","url":"https://claude.ai/api/organizations/org123456789/chat_conversations/conv123456789"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.files_analyzed, 1);
        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].service, Service::Claude);
        assert_eq!(report.candidates[0].likelihood, "conversation_detail");
        assert_eq!(report.service_summaries.len(), 1);
        assert_eq!(report.service_summaries[0].service, Service::Claude);
        assert_eq!(
            report.service_summaries[0].conversation_detail_candidates,
            1
        );
        assert_eq!(
            report.service_summaries[0].investigate_before_use_candidates,
            1
        );
        assert_eq!(
            report.service_observations[0]
                .conversation_detail
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://claude.ai/api/organizations/{id}/chat_conversations/{id}")
        );
        assert!(report.service_observations[0].history_list.is_none());
        assert!(report.service_observations[0]
            .notes
            .contains(&"auth_not_observed".to_owned()));
        assert!(report.observation_markdown.contains(
            "- conversation_detail: POST `https://claude.ai/api/organizations/{id}/chat_conversations/{id}`"
        ));
        assert!(report.observation_markdown.contains("- auth: none"));

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn classifies_generation_streams_as_do_not_call_directly() -> Result<()> {
        let root = temp_path("stream-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"stream-1","type":"Fetch","request":{"method":"POST","url":"https://chatgpt.com/backend-api/conversation","headers":{"Cookie":"redacted"},"postData":"{\"action\":\"next\"}"}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"stream-1","response":{"url":"https://chatgpt.com/backend-api/conversation","status":200,"mimeType":"text/event-stream"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.candidates.len(), 1);
        assert_eq!(report.candidates[0].likelihood, "stream");
        assert_eq!(report.candidates[0].api_family, "streaming_http");
        assert_eq!(report.service_summaries.len(), 1);
        assert_eq!(report.service_summaries[0].stream_candidates, 1);
        assert_eq!(
            report.service_summaries[0].do_not_call_directly_candidates,
            1
        );
        assert_eq!(
            report.service_observations[0]
                .generation_stream
                .as_ref()
                .map(|endpoint| endpoint.integration_policy.as_str()),
            Some("do_not_call_directly")
        );
        assert!(report.service_observations[0]
            .notes
            .contains(&"generation_or_streaming_endpoint_present".to_owned()));
        assert!(report
            .observation_markdown
            .contains("- generation_stream: POST `https://chatgpt.com/backend-api/conversation`"));
        assert!(report
            .observation_markdown
            .contains("policy=do_not_call_directly"));
        assert_eq!(
            report.candidates[0].integration_policy,
            "do_not_call_directly"
        );
        assert!(report.candidates[0]
            .policy_reasons
            .contains(&"generation_or_streaming_endpoint".to_owned()));

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn excludes_side_effect_endpoints_from_capture_candidates() -> Result<()> {
        let root = temp_path("side-effect-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"send","type":"Fetch","request":{"method":"POST","url":"https://chatgpt.com/backend-api/conversation","headers":{"Authorization":"Bearer redacted"},"postData":"{\"action\":\"next\"}"}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"send","response":{"url":"https://chatgpt.com/backend-api/conversation","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"delete","type":"Fetch","request":{"method":"DELETE","url":"https://chatgpt.com/backend-api/conversation/abc-123","headers":{"Authorization":"Bearer redacted"}}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"delete","response":{"url":"https://chatgpt.com/backend-api/conversation/abc-123","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"share","type":"Fetch","request":{"method":"POST","url":"https://chatgpt.com/backend-api/share/create","headers":{"Authorization":"Bearer redacted"},"postData":"{\"conversation_id\":\"abc-123\"}"}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"share","response":{"url":"https://chatgpt.com/backend-api/share/create","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"settings","type":"Fetch","request":{"method":"PATCH","url":"https://chatgpt.com/backend-api/settings/user","headers":{"Authorization":"Bearer redacted"},"postData":"{\"enabled\":true}"}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"settings","response":{"url":"https://chatgpt.com/backend-api/settings/user","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;

        assert_eq!(report.candidates.len(), 4);
        assert!(report
            .candidates
            .iter()
            .all(|candidate| candidate.likelihood == "side_effect"));
        assert!(report
            .candidates
            .iter()
            .all(|candidate| candidate.integration_policy == "do_not_call_directly"));
        assert_eq!(
            report.service_summaries[0].do_not_call_directly_candidates,
            4
        );
        assert!(report.service_observations[0].history_list.is_none());
        assert!(report.service_observations[0].conversation_detail.is_none());
        assert!(report.service_observations[0]
            .notes
            .contains(&"side_effect_endpoint_present".to_owned()));
        assert!(report.candidates.iter().all(|candidate| candidate
            .policy_reasons
            .contains(&"side_effect_endpoint".to_owned())));

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn prefers_chatgpt_conversation_detail_over_init() -> Result<()> {
        let root = temp_path("chatgpt-detail-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"conversation-detail","type":"Fetch","request":{"method":"GET","url":"https://chatgpt.com/backend-api/conversation/6a09907d-b654-8324-9867-28b13e0b244c","headers":{"Authorization":"Bearer redacted","OAI-Session-Id":"redacted","OAI-Device-Id":"redacted"}}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"conversation-detail","response":{"url":"https://chatgpt.com/backend-api/conversation/6a09907d-b654-8324-9867-28b13e0b244c","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"conversation-init","type":"Fetch","request":{"method":"POST","url":"https://chatgpt.com/backend-api/conversation/init","headers":{"Authorization":"Bearer redacted","OAI-Session-Id":"redacted","OAI-Device-Id":"redacted"}}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"conversation-init","response":{"url":"https://chatgpt.com/backend-api/conversation/init","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"history","type":"Fetch","request":{"method":"GET","url":"https://chatgpt.com/backend-api/conversations?offset=0&limit=28&order=updated&is_archived=false&is_starred=false","headers":{"Authorization":"Bearer redacted","OAI-Session-Id":"redacted","OAI-Device-Id":"redacted"}}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"history","response":{"url":"https://chatgpt.com/backend-api/conversations?offset=0&limit=28&order=updated&is_archived=false&is_starred=false","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"stream-status","type":"Fetch","request":{"method":"GET","url":"https://chatgpt.com/backend-api/conversation/6a09907d-b654-8324-9867-28b13e0b244c/stream_status","headers":{"Authorization":"Bearer redacted","OAI-Session-Id":"redacted","OAI-Device-Id":"redacted"}}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"stream-status","response":{"url":"https://chatgpt.com/backend-api/conversation/6a09907d-b654-8324-9867-28b13e0b244c/stream_status","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;
        let observation = &report.service_observations[0];

        assert_eq!(observation.service, Service::ChatGpt);
        assert_eq!(
            observation.conversation_detail.as_ref().map(|endpoint| (
                endpoint.method.as_str(),
                endpoint.endpoint_template.as_str()
            )),
            Some(("GET", "https://chatgpt.com/backend-api/conversation/{id}"))
        );
        assert_eq!(
            observation
                .history_list
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://chatgpt.com/backend-api/conversations?offset&limit&order&is_archived&is_starred")
        );
        assert_eq!(
            observation
                .generation_stream
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://chatgpt.com/backend-api/conversation/{id}/stream_status")
        );

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn classifies_claude_chat_conversations_v2_and_detail() -> Result<()> {
        let root = temp_path("claude-v2-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"detail","type":"XHR","request":{"method":"GET","url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations/87cc9170-6b14-420d-813a-32e2a244d98b?tree=True&rendering_mode=messages&render_all_tools=true&consistency=strong","headers":{"anthropic-client-version":"1.0.0","x-activity-session-id":"redacted"}}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"detail","response":{"url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations/87cc9170-6b14-420d-813a-32e2a244d98b?tree=True&rendering_mode=messages&render_all_tools=true&consistency=strong","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"title","type":"XHR","request":{"method":"POST","url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations/87cc9170-6b14-420d-813a-32e2a244d98b/title","headers":{"anthropic-client-version":"1.0.0","x-activity-session-id":"redacted"},"postData":"{\"title\":\"example\"}"}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"title","response":{"url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations/87cc9170-6b14-420d-813a-32e2a244d98b/title","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"history","type":"XHR","request":{"method":"GET","url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations_v2?limit=30&offset=30&consistency=eventual","headers":{"anthropic-client-version":"1.0.0","x-activity-session-id":"redacted"}}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"history","response":{"url":"https://claude.ai/api/organizations/603b6c4a-3b86-4f38-879e-3ab3d2638cf5/chat_conversations_v2?limit=30&offset=30&consistency=eventual","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;
        let observation = &report.service_observations[0];

        assert_eq!(observation.service, Service::Claude);
        assert_eq!(
            observation
                .conversation_detail
                .as_ref()
                .map(|endpoint| (endpoint.method.as_str(), endpoint.endpoint_template.as_str())),
            Some((
                "GET",
                "https://claude.ai/api/organizations/{id}/chat_conversations/{id}?tree&rendering_mode&render_all_tools&consistency",
            ))
        );
        assert_eq!(
            observation
                .history_list
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://claude.ai/api/organizations/{id}/chat_conversations_v2?limit&offset&consistency")
        );

        let _ = fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn classifies_gemini_batchexecute_rpcids() -> Result<()> {
        let root = temp_path("gemini-batchexecute-network-report");
        fs::create_dir_all(&root)?;
        fs::write(
            root.join("raw.ndjson"),
            r#"{"method":"Network.requestWillBeSent","params":{"requestId":"gemini-detail","type":"XHR","request":{"method":"POST","url":"https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=hNvQHb&source-path=%2Fapp%2F3bb9828bcc045166&bl=boq_assistant-bard-web-server&f.sid=123&hl=ja&_reqid=1&rt=c","headers":{"Content-Type":"application/x-www-form-urlencoded","X-Same-Domain":"1"},"postData":"f.req=%5B%5B%5B%22hNvQHb%22%2C%22%5B%5C%22c_3bb9828bcc045166%5C%22%2C10%2Cnull%2C1%5D%22%2Cnull%2C%22generic%22%5D%5D%5D&at=redacted"}}}"#
                .to_owned()
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"gemini-detail","response":{"url":"https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=hNvQHb&source-path=%2Fapp%2F3bb9828bcc045166&bl=boq_assistant-bard-web-server&f.sid=123&hl=ja&_reqid=1&rt=c","status":200,"mimeType":"application/json"}}}"#
                + "\n"
                + r#"{"method":"Network.requestWillBeSent","params":{"requestId":"gemini-history","type":"XHR","request":{"method":"POST","url":"https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=MaZiqc&source-path=%2Fapp%2F3bb9828bcc045166&bl=boq_assistant-bard-web-server&f.sid=123&hl=ja&_reqid=2&rt=c","headers":{"Content-Type":"application/x-www-form-urlencoded","X-Same-Domain":"1"},"postData":"f.req=%5B%5B%5B%22MaZiqc%22%2C%22%5B20%2C%5C%22opaque_page_token%5C%22%5D%22%2Cnull%2C%22generic%22%5D%5D%5D&at=redacted"}}}"#
                + "\n"
                + r#"{"method":"Network.responseReceived","params":{"requestId":"gemini-history","response":{"url":"https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=MaZiqc&source-path=%2Fapp%2F3bb9828bcc045166&bl=boq_assistant-bard-web-server&f.sid=123&hl=ja&_reqid=2&rt=c","status":200,"mimeType":"application/json"}}}"#,
        )?;

        let report = analyze_browser_trace_network_path(&root)?;
        let observation = &report.service_observations[0];

        assert_eq!(observation.service, Service::Gemini);
        assert_eq!(
            observation
                .conversation_detail
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=hNvQHb&source-path&bl&f.sid&hl&_reqid&rt")
        );
        assert_eq!(
            observation
                .history_list
                .as_ref()
                .map(|endpoint| endpoint.endpoint_template.as_str()),
            Some("https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=MaZiqc&source-path&bl&f.sid&hl&_reqid&rt")
        );
        assert_eq!(
            observation
                .conversation_detail
                .as_ref()
                .map(|endpoint| endpoint.request_shape.as_slice()),
            Some(["form_body".to_owned(), "rpc_endpoint".to_owned()].as_slice())
        );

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

use ai_chat_history_core::{
    default_database_path, scan_browser_history, ConnectionOptions, ConversationStore, ScanOptions,
    SearchResult,
};
use serde::Serialize;
use std::process::Command;

#[derive(Debug, Serialize)]
struct ScanResponse {
    scanned: usize,
    stored: usize,
    database_path: String,
}

#[tauri::command]
fn search_conversations(query: String, limit: Option<usize>) -> Result<Vec<SearchResult>, String> {
    let store = open_store()?;
    store
        .search(&query, limit.unwrap_or(30))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn scan_history(limit: Option<usize>) -> Result<ScanResponse, String> {
    let database_path = default_database_path();
    let records =
        scan_browser_history(&ScanOptions { limit }).map_err(|error| error.to_string())?;
    let mut store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let stored = store
        .upsert_many(&records)
        .map_err(|error| error.to_string())?;

    Ok(ScanResponse {
        scanned: records.len(),
        stored,
        database_path: database_path.display().to_string(),
    })
}

#[tauri::command]
fn open_conversation_url(url: String) -> Result<(), String> {
    let url = validate_open_url(&url)?;
    open_url_with_default_browser(url)
}

fn open_store() -> Result<ConversationStore, String> {
    ConversationStore::open(&ConnectionOptions {
        path: default_database_path(),
    })
    .map_err(|error| error.to_string())
}

fn validate_open_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();

    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Ok(trimmed)
    } else {
        Err("http/https URL only".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn open_url_with_default_browser(url: &str) -> Result<(), String> {
    run_open_command("open", [url])
}

#[cfg(target_os = "windows")]
fn open_url_with_default_browser(url: &str) -> Result<(), String> {
    run_open_command("explorer", [url])
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url_with_default_browser(url: &str) -> Result<(), String> {
    run_open_command("xdg-open", [url])
}

fn run_open_command<const N: usize>(program: &str, args: [&str; N]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| error.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            search_conversations,
            scan_history,
            open_conversation_url
        ])
        .run(tauri::generate_context!())
        .expect("failed to run desktop app");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_open_url_accepts_http_and_https() {
        assert_eq!(
            validate_open_url(" https://chatgpt.com/c/abc ").unwrap(),
            "https://chatgpt.com/c/abc"
        );
        assert_eq!(
            validate_open_url("http://localhost:1420").unwrap(),
            "http://localhost:1420"
        );
    }

    #[test]
    fn validate_open_url_rejects_non_web_schemes() {
        assert!(validate_open_url("file:///tmp/history.sqlite3").is_err());
        assert!(validate_open_url("javascript:alert(1)").is_err());
        assert!(validate_open_url("").is_err());
    }
}

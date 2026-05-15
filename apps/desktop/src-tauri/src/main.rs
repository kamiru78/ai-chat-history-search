use ai_chat_history_core::{
    default_database_path, scan_browser_history, ConnectionOptions, ConversationStore, ScanOptions,
    SearchResult,
};
use serde::Serialize;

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

fn open_store() -> Result<ConversationStore, String> {
    ConversationStore::open(&ConnectionOptions {
        path: default_database_path(),
    })
    .map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![search_conversations, scan_history])
        .run(tauri::generate_context!())
        .expect("failed to run desktop app");
}

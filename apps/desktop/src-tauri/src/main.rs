use ai_chat_history_core::{
    default_database_path, scan_browser_history, ConnectionOptions, ConversationStore, IndexStatus,
    ScanOptions, SearchFilters, SearchResult, Service,
};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Serialize)]
struct ScanResponse {
    scanned: usize,
    stored: usize,
    database_path: String,
}

#[derive(Debug, Serialize)]
struct FilterOptions {
    browsers: Vec<String>,
}

#[derive(Debug, Serialize)]
struct IndexStatusResponse {
    database_path: String,
    #[serde(flatten)]
    status: IndexStatus,
}

#[derive(Debug, Serialize)]
struct DeleteDatabaseResponse {
    database_path: String,
    removed_files: Vec<String>,
}

#[tauri::command]
fn search_conversations(
    query: String,
    limit: Option<usize>,
    services: Option<Vec<String>>,
    browsers: Option<Vec<String>>,
) -> Result<Vec<SearchResult>, String> {
    let store = open_store()?;
    let filters = SearchFilters {
        services: parse_services(services.unwrap_or_default())?,
        browsers: clean_filter_values(browsers.unwrap_or_default()),
    };

    store
        .search_with_filters(&query, &filters, limit.unwrap_or(30))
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
fn list_filter_options() -> Result<FilterOptions, String> {
    let store = open_store()?;
    let browsers = store.list_browsers().map_err(|error| error.to_string())?;

    Ok(FilterOptions { browsers })
}

#[tauri::command]
fn get_index_status() -> Result<IndexStatusResponse, String> {
    let database_path = default_database_path();
    let store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let status = store.index_status().map_err(|error| error.to_string())?;

    Ok(IndexStatusResponse {
        database_path: database_path.display().to_string(),
        status,
    })
}

#[tauri::command]
fn delete_local_database() -> Result<DeleteDatabaseResponse, String> {
    let database_path = default_database_path();
    let removed_files = remove_database_files(&database_path)?
        .into_iter()
        .map(|path| path.display().to_string())
        .collect();

    Ok(DeleteDatabaseResponse {
        database_path: database_path.display().to_string(),
        removed_files,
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

fn parse_services(values: Vec<String>) -> Result<Vec<Service>, String> {
    let mut services = Vec::new();

    for value in clean_filter_values(values) {
        let Some(service) = Service::from_str(&value) else {
            return Err(format!("unknown service filter: {value}"));
        };

        if !services.contains(&service) {
            services.push(service);
        }
    }

    Ok(services)
}

fn clean_filter_values(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .fold(Vec::new(), |mut acc, value| {
            if !acc.contains(&value) {
                acc.push(value);
            }
            acc
        })
}

fn remove_database_files(database_path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut removed_files = Vec::new();

    for path in sqlite_database_paths(database_path) {
        match fs::remove_file(&path) {
            Ok(()) => removed_files.push(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("failed to remove {}: {error}", path.display())),
        }
    }

    Ok(removed_files)
}

fn sqlite_database_paths(database_path: &Path) -> Vec<PathBuf> {
    vec![
        database_path.to_path_buf(),
        sqlite_sidecar_path(database_path, "-wal"),
        sqlite_sidecar_path(database_path, "-shm"),
    ]
}

fn sqlite_sidecar_path(database_path: &Path, suffix: &str) -> PathBuf {
    let mut path = database_path.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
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
            list_filter_options,
            get_index_status,
            delete_local_database,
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

    #[test]
    fn parse_services_rejects_unknown_values_and_deduplicates() {
        assert_eq!(
            parse_services(vec![
                "chatgpt".to_owned(),
                "chatgpt".to_owned(),
                " claude ".to_owned()
            ])
            .unwrap(),
            vec![Service::ChatGpt, Service::Claude]
        );
        assert!(parse_services(vec!["unknown".to_owned()]).is_err());
    }

    #[test]
    fn sqlite_database_paths_include_wal_and_shm_sidecars() {
        let path = PathBuf::from("/tmp/history.sqlite3");

        assert_eq!(
            sqlite_database_paths(&path),
            vec![
                PathBuf::from("/tmp/history.sqlite3"),
                PathBuf::from("/tmp/history.sqlite3-wal"),
                PathBuf::from("/tmp/history.sqlite3-shm")
            ]
        );
    }

    #[test]
    fn remove_database_files_removes_existing_files_and_ignores_missing_files() {
        let base = std::env::temp_dir().join(format!(
            "ai-chat-history-delete-test-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let wal = sqlite_sidecar_path(&base, "-wal");
        let shm = sqlite_sidecar_path(&base, "-shm");

        fs::write(&base, b"db").unwrap();
        fs::write(&wal, b"wal").unwrap();

        let removed_files = remove_database_files(&base).unwrap();

        assert_eq!(removed_files, vec![base.clone(), wal.clone()]);
        assert!(!base.exists());
        assert!(!wal.exists());
        assert!(!shm.exists());
    }
}

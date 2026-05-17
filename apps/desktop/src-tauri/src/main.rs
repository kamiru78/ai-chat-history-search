use ai_chat_history_core::{
    default_database_path, import_browser_trace_file, import_official_export_file,
    preview_browser_trace_file, preview_official_export_file, scan_browser_history,
    CaptureImportSummary, ConnectionOptions, ConversationStore, IndexStatus,
    OfficialImportBodyDeleteResult, OfficialImportSummary, RetentionCleanupResult, ScanOptions,
    SearchFilters, SearchResult, Service,
};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager,
};
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};

const MENU_SHOW: &str = "show";
const MENU_QUIT: &str = "quit";
const BROWSER_TRACE_CAPTURE_SCRIPT: &str = include_str!("browser_trace_capture.js");
const MAX_TRACE_CONVERSATIONS: u32 = 100;
const MAX_TRACE_MESSAGES_PER_CONVERSATION: u32 = 1_000;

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

#[derive(Debug, Serialize)]
struct OptimizeDatabaseResponse {
    database_path: String,
    before_bytes: u64,
    after_bytes: u64,
}

#[derive(Debug, Serialize)]
struct RetentionCleanupResponse {
    database_path: String,
    #[serde(flatten)]
    result: RetentionCleanupResult,
}

#[derive(Debug, Serialize)]
struct OfficialImportResponse {
    database_path: String,
    #[serde(flatten)]
    summary: OfficialImportSummary,
}

#[derive(Debug, Serialize)]
struct OfficialImportPreviewResponse {
    #[serde(flatten)]
    summary: OfficialImportSummary,
}

#[derive(Debug, Serialize)]
struct BrowserTraceImportResponse {
    database_path: String,
    #[serde(flatten)]
    summary: CaptureImportSummary,
}

#[derive(Debug, Serialize)]
struct BrowserTracePreviewResponse {
    #[serde(flatten)]
    summary: CaptureImportSummary,
}

#[derive(Debug, Serialize)]
struct BrowserTraceCaptureScriptResponse {
    script: String,
    target_hosts: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserTraceCaptureScriptConfig {
    service: String,
    account_label: String,
    workspace_label: String,
    max_conversations: u32,
    max_messages_per_conversation: u32,
}

#[derive(Debug, Serialize)]
struct DeleteOfficialImportBodiesResponse {
    database_path: String,
    #[serde(flatten)]
    result: OfficialImportBodyDeleteResult,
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
fn optimize_local_database() -> Result<OptimizeDatabaseResponse, String> {
    let database_path = default_database_path();
    let before_bytes = sqlite_database_size(&database_path)?;
    let store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;

    store
        .optimize_storage()
        .map_err(|error| error.to_string())?;
    let after_bytes = sqlite_database_size(&database_path)?;

    Ok(OptimizeDatabaseResponse {
        database_path: database_path.display().to_string(),
        before_bytes,
        after_bytes,
    })
}

#[tauri::command]
fn apply_retention(days: i64) -> Result<RetentionCleanupResponse, String> {
    let days = validate_retention_days(days)?;

    let database_path = default_database_path();
    let store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let result = store
        .prune_older_than_days(days)
        .map_err(|error| error.to_string())?;
    store
        .optimize_storage()
        .map_err(|error| error.to_string())?;

    Ok(RetentionCleanupResponse {
        database_path: database_path.display().to_string(),
        result,
    })
}

#[tauri::command]
fn import_official_export(path: String) -> Result<OfficialImportResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "export file does not exist: {}",
            import_path.display()
        ));
    }

    let database_path = default_database_path();
    let mut store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let summary =
        import_official_export_file(&mut store, &import_path).map_err(|error| error.to_string())?;

    Ok(OfficialImportResponse {
        database_path: database_path.display().to_string(),
        summary,
    })
}

#[tauri::command]
fn preview_official_export(path: String) -> Result<OfficialImportPreviewResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "export file does not exist: {}",
            import_path.display()
        ));
    }

    let summary = preview_official_export_file(&import_path).map_err(|error| error.to_string())?;
    Ok(OfficialImportPreviewResponse { summary })
}

#[tauri::command]
fn import_browser_trace(path: String) -> Result<BrowserTraceImportResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "browser trace file does not exist: {}",
            import_path.display()
        ));
    }

    let database_path = default_database_path();
    let mut store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let summary =
        import_browser_trace_file(&mut store, &import_path).map_err(|error| error.to_string())?;

    Ok(BrowserTraceImportResponse {
        database_path: database_path.display().to_string(),
        summary,
    })
}

#[tauri::command]
fn preview_browser_trace(path: String) -> Result<BrowserTracePreviewResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "browser trace file does not exist: {}",
            import_path.display()
        ));
    }

    let summary = preview_browser_trace_file(&import_path).map_err(|error| error.to_string())?;
    Ok(BrowserTracePreviewResponse { summary })
}

#[tauri::command]
fn build_browser_trace_capture_script(
    service: String,
    account_label: String,
    workspace_label: String,
    max_conversations: u32,
    max_messages_per_conversation: u32,
) -> Result<BrowserTraceCaptureScriptResponse, String> {
    build_browser_trace_capture_script_response(
        &service,
        &account_label,
        &workspace_label,
        max_conversations,
        max_messages_per_conversation,
    )
}

#[tauri::command]
fn delete_official_import_bodies() -> Result<DeleteOfficialImportBodiesResponse, String> {
    let database_path = default_database_path();
    let store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let result = store
        .delete_official_export_bodies()
        .map_err(|error| error.to_string())?;

    Ok(DeleteOfficialImportBodiesResponse {
        database_path: database_path.display().to_string(),
        result,
    })
}

fn validate_retention_days(days: i64) -> Result<i64, String> {
    if days < 1 {
        Err("retention days must be greater than zero".to_owned())
    } else {
        Ok(days)
    }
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

fn expand_user_path(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("export file path is empty".to_owned());
    }

    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home).join(rest));
        }
    }

    Ok(PathBuf::from(path))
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

fn build_browser_trace_capture_script_response(
    service: &str,
    account_label: &str,
    workspace_label: &str,
    max_conversations: u32,
    max_messages_per_conversation: u32,
) -> Result<BrowserTraceCaptureScriptResponse, String> {
    let service = Service::from_str(service.trim())
        .ok_or_else(|| format!("unknown browser trace service: {service}"))?;
    validate_capture_limit(
        "max conversations",
        max_conversations,
        MAX_TRACE_CONVERSATIONS,
    )?;
    validate_capture_limit(
        "max messages per conversation",
        max_messages_per_conversation,
        MAX_TRACE_MESSAGES_PER_CONVERSATION,
    )?;

    let config = BrowserTraceCaptureScriptConfig {
        service: service.as_str().to_owned(),
        account_label: clean_capture_label(account_label)
            .unwrap_or_else(|| "Browser trace".to_owned()),
        workspace_label: clean_capture_label(workspace_label)
            .unwrap_or_else(|| service.display_name().to_owned()),
        max_conversations,
        max_messages_per_conversation,
    };
    let config_json = serde_json::to_string(&config).map_err(|error| error.to_string())?;
    let script =
        BROWSER_TRACE_CAPTURE_SCRIPT.replace("__AI_CHAT_HISTORY_TRACE_CONFIG__", &config_json);

    Ok(BrowserTraceCaptureScriptResponse {
        script,
        target_hosts: target_hosts_for_service(service)
            .iter()
            .map(|host| (*host).to_owned())
            .collect(),
    })
}

fn validate_capture_limit(name: &str, value: u32, max: u32) -> Result<(), String> {
    if value == 0 || value > max {
        Err(format!("{name} must be between 1 and {max}"))
    } else {
        Ok(())
    }
}

fn clean_capture_label(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(120).collect())
    }
}

fn target_hosts_for_service(service: Service) -> &'static [&'static str] {
    match service {
        Service::ChatGpt => &["chatgpt.com", "chat.openai.com"],
        Service::Claude => &["claude.ai"],
        Service::Gemini => &["gemini.google.com"],
    }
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

fn sqlite_database_size(database_path: &Path) -> Result<u64, String> {
    sqlite_database_paths(database_path)
        .into_iter()
        .try_fold(0, |total, path| match fs::metadata(&path) {
            Ok(metadata) => Ok(total + metadata.len()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(total),
            Err(error) => Err(format!("failed to stat {}: {error}", path.display())),
        })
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
        .plugin(global_shortcut_plugin())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            setup_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            search_conversations,
            scan_history,
            list_filter_options,
            get_index_status,
            delete_local_database,
            optimize_local_database,
            apply_retention,
            import_official_export,
            preview_official_export,
            import_browser_trace,
            preview_browser_trace,
            build_browser_trace_capture_script,
            delete_official_import_bodies,
            open_conversation_url
        ])
        .run(tauri::generate_context!())
        .expect("failed to run desktop app");
}

fn global_shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_shortcut(show_window_shortcut())
        .expect("failed to create global shortcut")
        .with_handler(|app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                show_main_window(app);
            }
        })
        .build()
}

fn show_window_shortcut() -> Shortcut {
    Shortcut::new(
        Some(command_or_control_modifier() | Modifiers::SHIFT),
        Code::KeyK,
    )
}

#[cfg(target_os = "macos")]
fn command_or_control_modifier() -> Modifiers {
    Modifiers::SUPER
}

#[cfg(not(target_os = "macos"))]
fn command_or_control_modifier() -> Modifiers {
    Modifiers::CONTROL
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id(MENU_SHOW, "表示").build(app)?;
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "終了").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&show)
        .separator()
        .item(&quit)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("AI Chat History Search")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }

    tray.build(app)?;
    Ok(())
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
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
    fn validate_retention_days_rejects_zero_and_negative_values() {
        assert_eq!(validate_retention_days(30).unwrap(), 30);
        assert!(validate_retention_days(0).is_err());
        assert!(validate_retention_days(-1).is_err());
    }

    #[test]
    fn expand_user_path_rejects_empty_path_and_keeps_absolute_path() {
        assert!(expand_user_path("").is_err());
        assert_eq!(
            expand_user_path("/tmp/export.zip").unwrap(),
            PathBuf::from("/tmp/export.zip")
        );
    }

    #[test]
    fn show_window_shortcut_uses_shift_and_command_or_control_k() {
        assert!(show_window_shortcut()
            .matches(command_or_control_modifier() | Modifiers::SHIFT, Code::KeyK));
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

    #[test]
    fn sqlite_database_size_sums_existing_database_files() {
        let base = std::env::temp_dir().join(format!(
            "ai-chat-history-size-test-{}-{}.sqlite3",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let wal = sqlite_sidecar_path(&base, "-wal");
        let shm = sqlite_sidecar_path(&base, "-shm");

        fs::write(&base, b"123").unwrap();
        fs::write(&wal, b"12345").unwrap();

        assert_eq!(sqlite_database_size(&base).unwrap(), 8);

        let _ = fs::remove_file(&base);
        let _ = fs::remove_file(&wal);
        let _ = fs::remove_file(&shm);
    }

    #[test]
    fn browser_trace_capture_script_injects_config_and_target_hosts() {
        let response =
            build_browser_trace_capture_script_response("chatgpt", " Work ", "", 5, 12).unwrap();

        assert!(response.script.contains("\"service\":\"chatgpt\""));
        assert!(response.script.contains("\"accountLabel\":\"Work\""));
        assert!(response.script.contains("\"workspaceLabel\":\"ChatGPT\""));
        assert!(response.script.contains("\"maxConversations\":5"));
        assert!(!response.script.contains("__AI_CHAT_HISTORY_TRACE_CONFIG__"));
        assert_eq!(
            response.target_hosts,
            vec!["chatgpt.com".to_owned(), "chat.openai.com".to_owned()]
        );
    }

    #[test]
    fn browser_trace_capture_script_rejects_unknown_service_and_unsafe_limits() {
        assert!(build_browser_trace_capture_script_response("unknown", "", "", 1, 1).is_err());
        assert!(build_browser_trace_capture_script_response("claude", "", "", 0, 1).is_err());
        assert!(build_browser_trace_capture_script_response("gemini", "", "", 1, 0).is_err());
        assert!(build_browser_trace_capture_script_response(
            "chatgpt",
            "",
            "",
            MAX_TRACE_CONVERSATIONS + 1,
            1,
        )
        .is_err());
    }
}

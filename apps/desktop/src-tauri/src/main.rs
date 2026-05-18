use ai_chat_history_core::{
    analyze_browser_trace_network_path, default_database_path, import_browser_trace_file,
    import_official_export_file, import_web_session_capture_file, import_web_session_capture_json,
    preview_browser_trace_file, preview_official_export_file, preview_web_session_capture_file,
    scan_browser_history, BrowserTraceNetworkReport, CaptureImportSummary, CaptureSourceRecord,
    ConnectionOptions, ConversationStore, IndexStatus, OfficialImportBodyDeleteResult,
    OfficialImportSummary, RetentionCleanupResult, ScanOptions, SearchFilters, SearchResult,
    Service,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
const DEFAULT_CHROME_EXTENSION_ID: &str = "bkhaamaobenpdacdahbpgeoogkdpeilc";
const NATIVE_HOST_NAME: &str = "ai_chat_history_search";
const NATIVE_HOST_IMPORT_WEB_SESSION_CAPTURE: &str = "import_web_session_capture";
const NATIVE_HOST_MAX_MESSAGE_BYTES: usize = 10 * 1024 * 1024;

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
struct WebSessionCaptureImportResponse {
    database_path: String,
    #[serde(flatten)]
    summary: CaptureImportSummary,
}

#[derive(Debug, Serialize)]
struct WebSessionCapturePreviewResponse {
    #[serde(flatten)]
    summary: CaptureImportSummary,
}

#[derive(Debug, Serialize)]
struct NativeHostInstallResponse {
    manifest_path: String,
    host_path: String,
    allowed_origin: String,
}

#[derive(Debug, Serialize)]
struct NativeHostStatusResponse {
    manifest_path: String,
    expected_host_path: String,
    expected_allowed_origin: String,
    manifest_exists: bool,
    installed: bool,
    host_path: Option<String>,
    allowed_origins: Vec<String>,
    issues: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct NativeHostManifest {
    name: String,
    description: String,
    path: String,
    #[serde(rename = "type")]
    host_type: String,
    allowed_origins: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct NativeHostRequest {
    #[serde(rename = "type")]
    request_type: String,
    payload: Option<Value>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct NativeHostResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    database_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<CaptureImportSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct BrowserTraceNetworkAnalysisResponse {
    #[serde(flatten)]
    report: BrowserTraceNetworkReport,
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
fn list_capture_sources() -> Result<Vec<CaptureSourceRecord>, String> {
    let store = open_store()?;
    store
        .list_capture_sources()
        .map_err(|error| error.to_string())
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
fn import_web_session_capture(path: String) -> Result<WebSessionCaptureImportResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "web session capture file does not exist: {}",
            import_path.display()
        ));
    }

    let database_path = default_database_path();
    let mut store = ConversationStore::open(&ConnectionOptions {
        path: database_path.clone(),
    })
    .map_err(|error| error.to_string())?;
    let summary = import_web_session_capture_file(&mut store, &import_path)
        .map_err(|error| error.to_string())?;

    Ok(WebSessionCaptureImportResponse {
        database_path: database_path.display().to_string(),
        summary,
    })
}

#[tauri::command]
fn preview_web_session_capture(path: String) -> Result<WebSessionCapturePreviewResponse, String> {
    let import_path = expand_user_path(path.trim())?;
    if !import_path.is_file() {
        return Err(format!(
            "web session capture file does not exist: {}",
            import_path.display()
        ));
    }

    let summary =
        preview_web_session_capture_file(&import_path).map_err(|error| error.to_string())?;
    Ok(WebSessionCapturePreviewResponse { summary })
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

#[tauri::command]
fn analyze_browser_trace_network(
    path: String,
) -> Result<BrowserTraceNetworkAnalysisResponse, String> {
    let trace_path = expand_user_path(path.trim())?;
    if !trace_path.exists() {
        return Err(format!(
            "browser trace network path does not exist: {}",
            trace_path.display()
        ));
    }

    let report =
        analyze_browser_trace_network_path(&trace_path).map_err(|error| error.to_string())?;
    Ok(BrowserTraceNetworkAnalysisResponse { report })
}

#[tauri::command]
fn install_chrome_native_messaging_host(
    extension_id: String,
) -> Result<NativeHostInstallResponse, String> {
    install_chrome_native_messaging_host_for_current_exe(&extension_id)
}

#[tauri::command]
fn get_chrome_native_messaging_host_status(
    extension_id: String,
) -> Result<NativeHostStatusResponse, String> {
    let host_path = std::env::current_exe()
        .map_err(|error| format!("failed to get current executable path: {error}"))?;
    let manifest_dir = chrome_native_messaging_host_dir()?;
    chrome_native_messaging_host_status_at(&extension_id, &host_path, &manifest_dir)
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

fn install_chrome_native_messaging_host_for_current_exe(
    extension_id: &str,
) -> Result<NativeHostInstallResponse, String> {
    let host_path = std::env::current_exe()
        .map_err(|error| format!("failed to get current executable path: {error}"))?;
    let manifest_dir = chrome_native_messaging_host_dir()?;
    install_chrome_native_messaging_host_at(extension_id, &host_path, &manifest_dir)
}

fn install_chrome_native_messaging_host_at(
    extension_id: &str,
    host_path: &Path,
    manifest_dir: &Path,
) -> Result<NativeHostInstallResponse, String> {
    let extension_id = validate_chrome_extension_id(extension_id)?;
    if !host_path.is_absolute() {
        return Err(format!(
            "native messaging host path must be absolute: {}",
            host_path.display()
        ));
    }

    fs::create_dir_all(manifest_dir)
        .map_err(|error| format!("failed to create {}: {error}", manifest_dir.display()))?;
    let manifest_path = manifest_dir.join(format!("{NATIVE_HOST_NAME}.json"));
    let allowed_origin = format!("chrome-extension://{extension_id}/");
    let manifest = NativeHostManifest {
        name: NATIVE_HOST_NAME.to_owned(),
        description: "AI Chat History Search Native Messaging Host".to_owned(),
        path: host_path.display().to_string(),
        host_type: "stdio".to_owned(),
        allowed_origins: vec![allowed_origin.clone()],
    };
    let contents = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("failed to encode native host manifest: {error}"))?
        + "\n";
    fs::write(&manifest_path, contents)
        .map_err(|error| format!("failed to write {}: {error}", manifest_path.display()))?;

    Ok(NativeHostInstallResponse {
        manifest_path: manifest_path.display().to_string(),
        host_path: host_path.display().to_string(),
        allowed_origin,
    })
}

fn chrome_native_messaging_host_status_at(
    extension_id: &str,
    expected_host_path: &Path,
    manifest_dir: &Path,
) -> Result<NativeHostStatusResponse, String> {
    let extension_id = validate_chrome_extension_id(extension_id)?;
    if !expected_host_path.is_absolute() {
        return Err(format!(
            "native messaging host path must be absolute: {}",
            expected_host_path.display()
        ));
    }

    let manifest_path = manifest_dir.join(format!("{NATIVE_HOST_NAME}.json"));
    let manifest_path_string = manifest_path.display().to_string();
    let expected_host_path_string = expected_host_path.display().to_string();
    let expected_allowed_origin = format!("chrome-extension://{extension_id}/");

    if !manifest_path.exists() {
        return Ok(NativeHostStatusResponse {
            manifest_path: manifest_path_string,
            expected_host_path: expected_host_path_string,
            expected_allowed_origin,
            manifest_exists: false,
            installed: false,
            host_path: None,
            allowed_origins: Vec::new(),
            issues: vec!["manifest_not_found".to_owned()],
        });
    }

    let contents = match fs::read_to_string(&manifest_path) {
        Ok(contents) => contents,
        Err(error) => {
            return Ok(NativeHostStatusResponse {
                manifest_path: manifest_path_string,
                expected_host_path: expected_host_path_string,
                expected_allowed_origin,
                manifest_exists: true,
                installed: false,
                host_path: None,
                allowed_origins: Vec::new(),
                issues: vec![format!("manifest_read_failed:{error}")],
            });
        }
    };
    let manifest: NativeHostManifest = match serde_json::from_str(&contents) {
        Ok(manifest) => manifest,
        Err(error) => {
            return Ok(NativeHostStatusResponse {
                manifest_path: manifest_path_string,
                expected_host_path: expected_host_path_string,
                expected_allowed_origin,
                manifest_exists: true,
                installed: false,
                host_path: None,
                allowed_origins: Vec::new(),
                issues: vec![format!("manifest_json_invalid:{error}")],
            });
        }
    };

    let mut issues = Vec::new();
    if manifest.name != NATIVE_HOST_NAME {
        issues.push("name_mismatch".to_owned());
    }
    if manifest.host_type != "stdio" {
        issues.push("type_mismatch".to_owned());
    }
    if manifest.path != expected_host_path_string {
        issues.push("host_path_mismatch".to_owned());
    }
    if !manifest
        .allowed_origins
        .iter()
        .any(|origin| origin == &expected_allowed_origin)
    {
        issues.push("allowed_origin_missing".to_owned());
    }

    Ok(NativeHostStatusResponse {
        manifest_path: manifest_path_string,
        expected_host_path: expected_host_path_string,
        expected_allowed_origin,
        manifest_exists: true,
        installed: issues.is_empty(),
        host_path: Some(manifest.path),
        allowed_origins: manifest.allowed_origins,
        issues,
    })
}

fn validate_chrome_extension_id(extension_id: &str) -> Result<String, String> {
    let trimmed = extension_id.trim();
    if trimmed.len() != 32 || !trimmed.bytes().all(|byte| matches!(byte, b'a'..=b'p')) {
        return Err("Chrome extension ID must be 32 lowercase letters from a to p".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[cfg(target_os = "macos")]
fn chrome_native_messaging_host_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_owned())?;
    Ok(PathBuf::from(home).join("Library/Application Support/Google/Chrome/NativeMessagingHosts"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn chrome_native_messaging_host_dir() -> Result<PathBuf, String> {
    if let Some(config_home) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(config_home).join("google-chrome/NativeMessagingHosts"));
    }

    let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_owned())?;
    Ok(PathBuf::from(home).join(".config/google-chrome/NativeMessagingHosts"))
}

#[cfg(target_os = "windows")]
fn chrome_native_messaging_host_dir() -> Result<PathBuf, String> {
    Err("Chrome Native Messaging host install is not implemented for Windows yet".to_owned())
}

fn run_native_messaging_host() -> Result<(), String> {
    let database_path = default_database_path();
    let stdin = io::stdin();
    let stdout = io::stdout();
    run_native_messaging_host_io(stdin.lock(), stdout.lock(), &database_path)
}

fn run_native_messaging_host_io<R, W>(
    mut reader: R,
    mut writer: W,
    database_path: &Path,
) -> Result<(), String>
where
    R: io::Read,
    W: io::Write,
{
    while let Some(message) = read_native_message(&mut reader)? {
        let response = handle_native_host_message_json(&message, database_path);
        write_native_message(&mut writer, &response)?;
        writer
            .flush()
            .map_err(|error| format!("failed to flush native host response: {error}"))?;
    }

    Ok(())
}

fn handle_native_host_message_json(input: &str, database_path: &Path) -> NativeHostResponse {
    match handle_native_host_message_json_inner(input, database_path) {
        Ok(response) => response,
        Err(error) => NativeHostResponse {
            ok: false,
            database_path: None,
            summary: None,
            error: Some(error),
        },
    }
}

fn handle_native_host_message_json_inner(
    input: &str,
    database_path: &Path,
) -> Result<NativeHostResponse, String> {
    let request: NativeHostRequest = serde_json::from_str(input)
        .map_err(|error| format!("invalid native host JSON: {error}"))?;

    if request.request_type != NATIVE_HOST_IMPORT_WEB_SESSION_CAPTURE {
        return Err(format!(
            "unsupported native host message type: {}",
            request.request_type
        ));
    }

    let payload = request
        .payload
        .ok_or_else(|| "native host message is missing payload".to_owned())?;
    let contents = serde_json::to_string(&payload)
        .map_err(|error| format!("failed to encode capture payload: {error}"))?;
    let mut store = ConversationStore::open(&ConnectionOptions {
        path: database_path.to_path_buf(),
    })
    .map_err(|error| error.to_string())?;
    let summary = import_web_session_capture_json(&mut store, &contents)
        .map_err(|error| error.to_string())?;

    Ok(NativeHostResponse {
        ok: true,
        database_path: Some(database_path.display().to_string()),
        summary: Some(summary),
        error: None,
    })
}

fn read_native_message<R: io::Read>(reader: &mut R) -> Result<Option<String>, String> {
    let mut length_bytes = [0_u8; 4];
    match reader.read_exact(&mut length_bytes) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => {
            return Err(format!(
                "failed to read native host message length: {error}"
            ))
        }
    }

    let length = u32::from_le_bytes(length_bytes) as usize;
    if length > NATIVE_HOST_MAX_MESSAGE_BYTES {
        return Err(format!("native host message is too large: {length} bytes"));
    }

    let mut buffer = vec![0_u8; length];
    reader
        .read_exact(&mut buffer)
        .map_err(|error| format!("failed to read native host message body: {error}"))?;
    String::from_utf8(buffer)
        .map(Some)
        .map_err(|error| format!("native host message is not UTF-8: {error}"))
}

fn write_native_message<W: io::Write, T: Serialize>(
    writer: &mut W,
    message: &T,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(message)
        .map_err(|error| format!("failed to encode native host response: {error}"))?;
    let length = u32::try_from(bytes.len())
        .map_err(|_| format!("native host response is too large: {} bytes", bytes.len()))?;
    writer
        .write_all(&length.to_le_bytes())
        .map_err(|error| format!("failed to write native host response length: {error}"))?;
    writer
        .write_all(&bytes)
        .map_err(|error| format!("failed to write native host response body: {error}"))?;
    Ok(())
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
    let args = std::env::args().collect::<Vec<_>>();
    if should_run_native_messaging_host(&args) {
        if let Err(error) = run_native_messaging_host() {
            eprintln!("native messaging host failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(extension_id) = cli_arg_value_or_default(
        &args,
        "--install-chrome-native-messaging-host",
        DEFAULT_CHROME_EXTENSION_ID,
    ) {
        match install_chrome_native_messaging_host_for_current_exe(&extension_id) {
            Ok(response) => {
                println!(
                    "installed Chrome Native Messaging host manifest: {}",
                    response.manifest_path
                );
            }
            Err(error) => {
                eprintln!("failed to install Chrome Native Messaging host: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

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
            list_capture_sources,
            get_index_status,
            delete_local_database,
            optimize_local_database,
            apply_retention,
            import_official_export,
            preview_official_export,
            import_browser_trace,
            preview_browser_trace,
            import_web_session_capture,
            preview_web_session_capture,
            analyze_browser_trace_network,
            install_chrome_native_messaging_host,
            get_chrome_native_messaging_host_status,
            delete_official_import_bodies,
            open_conversation_url
        ])
        .run(tauri::generate_context!())
        .expect("failed to run desktop app");
}

fn should_run_native_messaging_host(args: &[String]) -> bool {
    args.iter()
        .skip(1)
        .any(|arg| arg == "--native-messaging-host" || arg.starts_with("chrome-extension://"))
}

fn cli_arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find_map(|window| (window[0] == flag).then(|| window[1].clone()))
}

fn cli_arg_value_or_default(args: &[String], flag: &str, default_value: &str) -> Option<String> {
    if let Some(value) = cli_arg_value(args, flag) {
        if !value.starts_with("--") {
            return Some(value);
        }
    }

    args.iter()
        .any(|arg| arg == flag)
        .then(|| default_value.to_owned())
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
    fn native_messaging_mode_detects_dev_flag_and_chrome_origin() {
        assert!(should_run_native_messaging_host(&[
            "app".to_owned(),
            "--native-messaging-host".to_owned()
        ]));
        assert!(should_run_native_messaging_host(&[
            "app".to_owned(),
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/".to_owned()
        ]));
        assert!(!should_run_native_messaging_host(&["app".to_owned()]));
    }

    #[test]
    fn cli_arg_value_reads_following_value() {
        assert_eq!(
            cli_arg_value(
                &[
                    "app".to_owned(),
                    "--install-chrome-native-messaging-host".to_owned(),
                    "abcdefghijklmnopabcdefghijklmnop".to_owned()
                ],
                "--install-chrome-native-messaging-host"
            ),
            Some("abcdefghijklmnopabcdefghijklmnop".to_owned())
        );
        assert_eq!(cli_arg_value(&["app".to_owned()], "--missing"), None);
        assert_eq!(
            cli_arg_value_or_default(
                &[
                    "app".to_owned(),
                    "--install-chrome-native-messaging-host".to_owned()
                ],
                "--install-chrome-native-messaging-host",
                DEFAULT_CHROME_EXTENSION_ID
            ),
            Some(DEFAULT_CHROME_EXTENSION_ID.to_owned())
        );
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
    fn validates_chrome_extension_id_shape() {
        assert_eq!(
            validate_chrome_extension_id(DEFAULT_CHROME_EXTENSION_ID).unwrap(),
            DEFAULT_CHROME_EXTENSION_ID
        );
        assert!(validate_chrome_extension_id("abcdefghijklmnop").is_err());
        assert!(validate_chrome_extension_id("abcdefghijklmnopabcdefghijklmnoq").is_err());
        assert!(validate_chrome_extension_id("ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP").is_err());
    }

    #[test]
    fn installs_chrome_native_messaging_manifest() {
        let manifest_dir = temp_directory_path("native-manifest");
        let host_path = manifest_dir.join("ai-chat-history-desktop");

        fs::create_dir_all(&manifest_dir).unwrap();
        fs::write(&host_path, b"host").unwrap();

        let response = install_chrome_native_messaging_host_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &host_path,
            &manifest_dir,
        )
        .unwrap();
        let manifest_path = manifest_dir.join(format!("{NATIVE_HOST_NAME}.json"));
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        let host_path_string = host_path.display().to_string();
        let allowed_origin = format!("chrome-extension://{DEFAULT_CHROME_EXTENSION_ID}/");

        assert_eq!(response.manifest_path, manifest_path.display().to_string());
        assert_eq!(response.host_path, host_path_string);
        assert_eq!(response.allowed_origin, allowed_origin);
        assert_eq!(
            manifest
                .pointer("/name")
                .and_then(serde_json::Value::as_str),
            Some(NATIVE_HOST_NAME)
        );
        assert_eq!(
            manifest
                .pointer("/path")
                .and_then(serde_json::Value::as_str),
            Some(response.host_path.as_str())
        );
        assert_eq!(
            manifest
                .pointer("/type")
                .and_then(serde_json::Value::as_str),
            Some("stdio")
        );
        assert_eq!(
            manifest
                .pointer("/allowed_origins/0")
                .and_then(serde_json::Value::as_str),
            Some(response.allowed_origin.as_str())
        );

        let _ = fs::remove_dir_all(&manifest_dir);
    }

    #[test]
    fn native_messaging_host_status_reports_missing_manifest() {
        let manifest_dir = temp_directory_path("native-manifest-missing");
        let host_path = manifest_dir.join("ai-chat-history-desktop");

        fs::create_dir_all(&manifest_dir).unwrap();

        let status = chrome_native_messaging_host_status_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &host_path,
            &manifest_dir,
        )
        .unwrap();

        assert!(!status.manifest_exists);
        assert!(!status.installed);
        assert_eq!(status.host_path, None);
        assert_eq!(status.issues, vec!["manifest_not_found"]);

        let _ = fs::remove_dir_all(&manifest_dir);
    }

    #[test]
    fn native_messaging_host_status_verifies_installed_manifest() {
        let manifest_dir = temp_directory_path("native-manifest-status");
        let host_path = manifest_dir.join("ai-chat-history-desktop");

        fs::create_dir_all(&manifest_dir).unwrap();
        fs::write(&host_path, b"host").unwrap();
        let install_response = install_chrome_native_messaging_host_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &host_path,
            &manifest_dir,
        )
        .unwrap();

        let status = chrome_native_messaging_host_status_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &host_path,
            &manifest_dir,
        )
        .unwrap();

        assert!(status.manifest_exists);
        assert!(status.installed);
        assert_eq!(status.host_path, Some(install_response.host_path));
        assert_eq!(
            status.allowed_origins,
            vec![install_response.allowed_origin]
        );
        assert!(status.issues.is_empty());

        let _ = fs::remove_dir_all(&manifest_dir);
    }

    #[test]
    fn native_messaging_host_status_detects_stale_host_path() {
        let manifest_dir = temp_directory_path("native-manifest-stale");
        let old_host_path = manifest_dir.join("old-ai-chat-history-desktop");
        let new_host_path = manifest_dir.join("new-ai-chat-history-desktop");

        fs::create_dir_all(&manifest_dir).unwrap();
        fs::write(&old_host_path, b"old host").unwrap();
        fs::write(&new_host_path, b"new host").unwrap();
        install_chrome_native_messaging_host_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &old_host_path,
            &manifest_dir,
        )
        .unwrap();

        let status = chrome_native_messaging_host_status_at(
            DEFAULT_CHROME_EXTENSION_ID,
            &new_host_path,
            &manifest_dir,
        )
        .unwrap();

        assert!(status.manifest_exists);
        assert!(!status.installed);
        assert_eq!(status.host_path, Some(old_host_path.display().to_string()));
        assert_eq!(status.issues, vec!["host_path_mismatch"]);

        let _ = fs::remove_dir_all(&manifest_dir);
    }

    #[test]
    fn native_messaging_manifest_requires_absolute_host_path() {
        let manifest_dir = temp_directory_path("native-manifest-relative");

        assert!(install_chrome_native_messaging_host_at(
            DEFAULT_CHROME_EXTENSION_ID,
            Path::new("relative-host"),
            &manifest_dir,
        )
        .is_err());
    }

    #[test]
    fn native_host_imports_web_session_capture_payload() {
        let db = temp_database_path("native-import");
        let request = serde_json::json!({
            "type": "import_web_session_capture",
            "payload": {
                "conversations": [
                    {
                        "source_type": "web_session_capture",
                        "service": "chatgpt",
                        "conversation_id": "native-123",
                        "title": "Native Messaging Capture",
                        "url": "https://chatgpt.com/c/native-123",
                        "canonical_url": "https://chatgpt.com/c/native-123",
                        "captured_at": "2026-05-18T00:00:00Z",
                        "capture_status": "complete",
                        "messages": [
                            { "role": "user", "index": 0, "text": "native host searchable text" }
                        ]
                    }
                ]
            }
        })
        .to_string();

        let response = handle_native_host_message_json(&request, &db);

        assert!(response.ok);
        assert_eq!(response.error, None);
        assert_eq!(
            response.summary.unwrap(),
            CaptureImportSummary {
                conversations_imported: 1,
                messages_imported: 1,
                conversations_created: 1,
                conversations_updated: 0,
                messages_replaced: 0,
            }
        );

        let store = ConversationStore::open(&ConnectionOptions { path: db.clone() }).unwrap();
        let results = store.search("native host searchable", 10).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "chatgpt:native-123");

        remove_temp_database(&db);
    }

    #[test]
    fn native_host_rejects_unknown_message_types() {
        let db = temp_database_path("native-reject");
        let response = handle_native_host_message_json(
            r#"{ "type": "delete_everything", "payload": {} }"#,
            &db,
        );

        assert!(!response.ok);
        assert!(response
            .error
            .unwrap()
            .contains("unsupported native host message type"));

        remove_temp_database(&db);
    }

    #[test]
    fn native_host_io_uses_length_prefixed_json() {
        let db = temp_database_path("native-io");
        let request = serde_json::json!({
            "type": "import_web_session_capture",
            "payload": {
                "conversations": [
                    {
                        "service": "chatgpt",
                        "conversation_id": "native-io",
                        "title": "Native IO Capture",
                        "url": "https://chatgpt.com/c/native-io",
                        "messages": [
                            { "role": "assistant", "index": 0, "text": "native io text" }
                        ]
                    }
                ]
            }
        })
        .to_string();
        let mut input = Vec::new();
        input.extend_from_slice(&(request.len() as u32).to_le_bytes());
        input.extend_from_slice(request.as_bytes());
        let mut output = Vec::new();

        run_native_messaging_host_io(io::Cursor::new(input), &mut output, &db).unwrap();

        let length = u32::from_le_bytes(output[0..4].try_into().unwrap()) as usize;
        let response: serde_json::Value = serde_json::from_slice(&output[4..4 + length]).unwrap();
        assert_eq!(
            response.get("ok").and_then(serde_json::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            response
                .pointer("/summary/messages_imported")
                .and_then(serde_json::Value::as_u64),
            Some(1)
        );

        remove_temp_database(&db);
    }

    fn temp_database_path(label: &str) -> PathBuf {
        temp_directory_path(label).with_extension("sqlite3")
    }

    fn temp_directory_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ai-chat-history-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn remove_temp_database(path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(sqlite_sidecar_path(path, "-wal"));
        let _ = fs::remove_file(sqlite_sidecar_path(path, "-shm"));
    }
}

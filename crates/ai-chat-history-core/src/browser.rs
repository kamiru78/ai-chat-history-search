use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::Serialize;

use crate::model::ConversationRecord;
use crate::service::classify_url;
use crate::time::chrome_time_to_utc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrowserProfile {
    pub browser: String,
    pub profile: String,
    pub history_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ScanSummary {
    pub profiles_scanned: usize,
    pub records_found: usize,
}

pub fn scan_browser_history(options: &ScanOptions) -> Result<Vec<ConversationRecord>> {
    let mut records = Vec::new();

    for profile in discover_chromium_profiles()? {
        let profile_records = scan_chromium_profile(&profile, options)
            .with_context(|| format!("failed to scan {}", profile.history_path.display()))?;
        records.extend(profile_records);
    }

    Ok(records)
}

pub fn discover_chromium_profiles() -> Result<Vec<BrowserProfile>> {
    let home = home_dir().context("HOME is not set")?;
    let candidates = chromium_browser_roots(&home);
    let mut profiles = Vec::new();

    for (browser, root) in candidates {
        if !root.exists() {
            continue;
        }

        for entry in
            fs::read_dir(&root).with_context(|| format!("failed to read {}", root.display()))?
        {
            let entry = entry?;
            let path = entry.path();

            if !path.is_dir() {
                continue;
            }

            let history_path = path.join("History");
            if !history_path.is_file() {
                continue;
            }

            let profile = entry.file_name().to_string_lossy().into_owned();
            profiles.push(BrowserProfile {
                browser: browser.to_owned(),
                profile,
                history_path,
            });
        }
    }

    profiles.sort_by(|a, b| {
        a.browser
            .cmp(&b.browser)
            .then_with(|| a.profile.cmp(&b.profile))
    });
    Ok(profiles)
}

fn chromium_browser_roots(home: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        (
            "Chrome",
            home.join("Library/Application Support/Google/Chrome"),
        ),
        (
            "Edge",
            home.join("Library/Application Support/Microsoft Edge"),
        ),
        (
            "Brave",
            home.join("Library/Application Support/BraveSoftware/Brave-Browser"),
        ),
        (
            "Arc",
            home.join("Library/Application Support/Arc/User Data"),
        ),
    ]
}

fn scan_chromium_profile(
    profile: &BrowserProfile,
    options: &ScanOptions,
) -> Result<Vec<ConversationRecord>> {
    let copied_history = copy_to_temp(&profile.history_path)?;
    let result = scan_chromium_history_copy(profile, &copied_history, options);
    let _ = fs::remove_file(&copied_history);
    result
}

fn copy_to_temp(path: &Path) -> Result<PathBuf> {
    let mut target = env::temp_dir();
    let unique_name = format!(
        "ai-chat-history-{}-{}.sqlite",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    target.push(unique_name);

    fs::copy(path, &target).with_context(|| {
        format!(
            "failed to copy history DB from {} to {}",
            path.display(),
            target.display()
        )
    })?;

    Ok(target)
}

fn scan_chromium_history_copy(
    profile: &BrowserProfile,
    history_path: &Path,
    options: &ScanOptions,
) -> Result<Vec<ConversationRecord>> {
    let connection =
        Connection::open_with_flags(history_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| {
                format!(
                    "failed to open copied history DB {}",
                    history_path.display()
                )
            })?;

    let limit = options.limit.unwrap_or(2_000);
    let mut statement = connection.prepare(
        r#"
        SELECT url, title, last_visit_time
          FROM urls
         WHERE url LIKE '%chatgpt.com/c/%'
            OR url LIKE '%chat.openai.com/c/%'
            OR url LIKE '%claude.ai/chat/%'
            OR url LIKE '%gemini.google.com/app%'
         ORDER BY last_visit_time DESC
         LIMIT ?1
        "#,
    )?;

    let rows = statement.query_map([limit as i64], |row| {
        let url: String = row.get(0)?;
        let title: String = row.get(1)?;
        let last_visit_time: i64 = row.get(2)?;
        Ok((url, title, last_visit_time))
    })?;

    let mut records = Vec::new();

    for row in rows {
        let (url, title, last_visit_time) = row?;
        let Some(classified) = classify_url(&url) else {
            continue;
        };

        let visited_at = chrome_time_to_utc(last_visit_time);
        let id = conversation_id(
            &classified.service,
            classified.conversation_id.as_deref(),
            &classified.canonical_url,
        );

        records.push(ConversationRecord {
            id,
            service: classified.service,
            conversation_id: classified.conversation_id,
            title,
            url,
            canonical_url: classified.canonical_url,
            browser: profile.browser.clone(),
            profile: profile.profile.clone(),
            visited_at,
        });
    }

    Ok(records)
}

fn conversation_id(
    service: &crate::service::Service,
    conversation_id: Option<&str>,
    canonical_url: &str,
) -> String {
    match conversation_id {
        Some(value) => format!("{}:{value}", service.as_str()),
        None => format!("{}:{canonical_url}", service.as_str()),
    }
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

#[allow(dead_code)]
fn _assert_datetime_send_sync(_: DateTime<Utc>) {}

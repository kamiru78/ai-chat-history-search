use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::model::{ConversationRecord, SearchResult};
use crate::service::Service;

#[derive(Debug, Clone)]
pub struct ConnectionOptions {
    pub path: PathBuf,
}

pub struct ConversationStore {
    connection: Connection,
}

impl ConversationStore {
    pub fn open(options: &ConnectionOptions) -> Result<Self> {
        if let Some(parent) = options.path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }

        let connection = Connection::open(&options.path)
            .with_context(|| format!("failed to open {}", options.path.display()))?;
        let store = Self { connection };
        store.migrate()?;
        Ok(store)
    }

    pub fn upsert_conversation(&self, record: &ConversationRecord) -> Result<()> {
        upsert_conversation_on(&self.connection, record)
    }

    pub fn upsert_many(&mut self, records: &[ConversationRecord]) -> Result<usize> {
        let transaction = self.connection.transaction()?;

        for record in records {
            upsert_conversation_on(&transaction, record)?;
        }

        transaction.commit()?;
        Ok(records.len())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let mut results = self.search_fts(query, limit)?;

        if results.len() < limit {
            let fallback = self.search_like(query, limit)?;
            for result in fallback {
                if results.iter().all(|existing| existing.id != result.id) {
                    results.push(result);
                }

                if results.len() >= limit {
                    break;
                }
            }
        }

        Ok(results)
    }

    fn migrate(&self) -> Result<()> {
        self.connection.execute_batch(
            r#"
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS conversations (
              id TEXT PRIMARY KEY,
              service TEXT NOT NULL,
              conversation_id TEXT,
              title TEXT NOT NULL DEFAULT '',
              url TEXT NOT NULL,
              canonical_url TEXT NOT NULL,
              browser TEXT NOT NULL,
              profile TEXT NOT NULL,
              first_seen_at TEXT NOT NULL,
              last_seen_at TEXT NOT NULL,
              body_captured_at TEXT,
              has_body INTEGER NOT NULL DEFAULT 0,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS conversation_visits (
              id TEXT PRIMARY KEY,
              conversation_id TEXT NOT NULL,
              browser TEXT NOT NULL,
              profile TEXT NOT NULL,
              visited_at TEXT NOT NULL,
              source TEXT NOT NULL,
              FOREIGN KEY (conversation_id) REFERENCES conversations(id)
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS conversations_fts USING fts5(
              title,
              url,
              service,
              browser,
              profile,
              content='conversations',
              content_rowid='rowid'
            );

            CREATE TRIGGER IF NOT EXISTS conversations_ai AFTER INSERT ON conversations BEGIN
              INSERT INTO conversations_fts(rowid, title, url, service, browser, profile)
              VALUES (new.rowid, new.title, new.url, new.service, new.browser, new.profile);
            END;

            CREATE TRIGGER IF NOT EXISTS conversations_ad AFTER DELETE ON conversations BEGIN
              INSERT INTO conversations_fts(conversations_fts, rowid, title, url, service, browser, profile)
              VALUES ('delete', old.rowid, old.title, old.url, old.service, old.browser, old.profile);
            END;

            CREATE TRIGGER IF NOT EXISTS conversations_au AFTER UPDATE ON conversations BEGIN
              INSERT INTO conversations_fts(conversations_fts, rowid, title, url, service, browser, profile)
              VALUES ('delete', old.rowid, old.title, old.url, old.service, old.browser, old.profile);
              INSERT INTO conversations_fts(rowid, title, url, service, browser, profile)
              VALUES (new.rowid, new.title, new.url, new.service, new.browser, new.profile);
            END;
            "#,
        )?;

        let fts_has_rows: Option<i64> = self
            .connection
            .query_row("SELECT rowid FROM conversations_fts LIMIT 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if fts_has_rows.is_none() {
            self.connection.execute(
                "INSERT INTO conversations_fts(conversations_fts) VALUES('rebuild')",
                [],
            )?;
        }

        Ok(())
    }

    fn search_fts(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let Some(fts_query) = to_fts_query(query) else {
            return Ok(Vec::new());
        };

        let mut statement = self.connection.prepare(
            r#"
            SELECT c.id, c.service, c.title, c.url, c.browser, c.profile, c.last_seen_at, c.has_body
              FROM conversations_fts f
              JOIN conversations c ON c.rowid = f.rowid
             WHERE conversations_fts MATCH ?1
             ORDER BY rank, c.last_seen_at DESC
             LIMIT ?2
            "#,
        )?;

        let rows = statement.query_map(params![fts_query, limit as i64], search_result_from_row)?;
        rows_to_results(rows)
    }

    fn search_like(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let pattern = format!("%{}%", query.trim());
        let mut statement = self.connection.prepare(
            r#"
            SELECT id, service, title, url, browser, profile, last_seen_at, has_body
              FROM conversations
             WHERE title LIKE ?1
                OR url LIKE ?1
                OR service LIKE ?1
                OR browser LIKE ?1
                OR profile LIKE ?1
             ORDER BY last_seen_at DESC
             LIMIT ?2
            "#,
        )?;

        let rows = statement.query_map(params![pattern, limit as i64], search_result_from_row)?;
        rows_to_results(rows)
    }
}

fn upsert_conversation_on(connection: &Connection, record: &ConversationRecord) -> Result<()> {
    let now = Utc::now();

    connection.execute(
        r#"
        INSERT INTO conversations (
          id, service, conversation_id, title, url, canonical_url,
          browser, profile, first_seen_at, last_seen_at, has_body,
          created_at, updated_at
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, ?6,
          ?7, ?8, ?9, ?9, 0,
          ?10, ?10
        )
        ON CONFLICT(id) DO UPDATE SET
          title = CASE
            WHEN excluded.last_seen_at >= conversations.last_seen_at
            THEN excluded.title
            ELSE conversations.title
          END,
          url = CASE
            WHEN excluded.last_seen_at >= conversations.last_seen_at
            THEN excluded.url
            ELSE conversations.url
          END,
          canonical_url = CASE
            WHEN excluded.last_seen_at >= conversations.last_seen_at
            THEN excluded.canonical_url
            ELSE conversations.canonical_url
          END,
          browser = CASE
            WHEN excluded.last_seen_at >= conversations.last_seen_at
            THEN excluded.browser
            ELSE conversations.browser
          END,
          profile = CASE
            WHEN excluded.last_seen_at >= conversations.last_seen_at
            THEN excluded.profile
            ELSE conversations.profile
          END,
          last_seen_at = CASE
            WHEN excluded.last_seen_at > conversations.last_seen_at
            THEN excluded.last_seen_at
            ELSE conversations.last_seen_at
          END,
          updated_at = excluded.updated_at
        "#,
        params![
            &record.id,
            record.service.as_str(),
            record.conversation_id.as_deref(),
            &record.title,
            &record.url,
            &record.canonical_url,
            &record.browser,
            &record.profile,
            record.visited_at,
            now,
        ],
    )?;

    connection.execute(
        r#"
        INSERT INTO conversation_visits (
          id, conversation_id, browser, profile, visited_at, source
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, 'browser_history'
        )
        ON CONFLICT(id) DO NOTHING
        "#,
        params![
            format!(
                "{}:{}:{}:{}",
                record.id,
                record.browser,
                record.profile,
                record.visited_at.timestamp_micros()
            ),
            &record.id,
            &record.browser,
            &record.profile,
            record.visited_at,
        ],
    )?;

    Ok(())
}

pub fn default_database_path() -> PathBuf {
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library/Application Support/ai-chat-history-search/history.sqlite3");
    }

    PathBuf::from("history.sqlite3")
}

fn to_fts_query(query: &str) -> Option<String> {
    let terms = query
        .split_whitespace()
        .map(|term| term.trim_matches('"'))
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

fn rows_to_results(
    rows: rusqlite::MappedRows<
        '_,
        impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<SearchResult>,
    >,
) -> Result<Vec<SearchResult>> {
    let mut results = Vec::new();

    for row in rows {
        results.push(row?);
    }

    Ok(results)
}

fn search_result_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SearchResult> {
    let service: String = row.get(1)?;
    let last_seen_at: DateTime<Utc> = row.get(6)?;
    let has_body: i64 = row.get(7)?;

    Ok(SearchResult {
        id: row.get(0)?,
        service: Service::from_str(&service).unwrap_or(Service::ChatGpt),
        title: row.get(2)?,
        url: row.get(3)?,
        browser: row.get(4)?,
        profile: row.get(5)?,
        last_seen_at,
        has_body: has_body != 0,
    })
}

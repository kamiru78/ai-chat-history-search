use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

use crate::model::{
    CaptureImportSummary, CaptureSourceDescriptor, CaptureSourceRecord, CaptureSourceType,
    CaptureStatus, CapturedConversation, CapturedMessage, ConversationRecord, IndexBucket,
    IndexStatus, OfficialImportBodyDeleteResult, OfficialImportConversation, OfficialImportSummary,
    RetentionCleanupResult, SearchFilters, SearchResult,
};
use crate::service::Service;

const CAPTURE_STATUS_ACTIVE: &str = "active";

#[derive(Debug, Clone, Default)]
struct MessageImportResult {
    inserted: usize,
    replaced: usize,
}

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

    pub fn import_official_conversations(
        &mut self,
        conversations: &[OfficialImportConversation],
    ) -> Result<OfficialImportSummary> {
        let captured = conversations
            .iter()
            .map(captured_from_official_conversation)
            .collect::<Vec<_>>();
        let summary = self.import_captured_conversations(&captured)?;

        Ok(OfficialImportSummary {
            files_processed: 0,
            conversations_imported: summary.conversations_imported,
            messages_imported: summary.messages_imported,
            conversations_created: summary.conversations_created,
            conversations_updated: summary.conversations_updated,
            messages_replaced: summary.messages_replaced,
        })
    }

    pub fn import_captured_conversations(
        &mut self,
        conversations: &[CapturedConversation],
    ) -> Result<CaptureImportSummary> {
        let transaction = self.connection.transaction()?;
        let mut messages_imported = 0;
        let mut messages_replaced = 0;
        let mut conversations_created = 0;
        let mut conversations_updated = 0;

        for conversation in conversations {
            let existed = conversation_exists_on(&transaction, &conversation.id)?;
            upsert_captured_conversation_on(&transaction, conversation)?;
            let message_result = upsert_captured_messages_on(&transaction, conversation)?;
            messages_imported += message_result.inserted;
            messages_replaced += message_result.replaced;

            if existed {
                conversations_updated += 1;
            } else {
                conversations_created += 1;
            }
        }

        transaction.commit()?;
        Ok(CaptureImportSummary {
            conversations_imported: conversations.len(),
            messages_imported,
            conversations_created,
            conversations_updated,
            messages_replaced,
        })
    }

    pub fn delete_official_export_bodies(&self) -> Result<OfficialImportBodyDeleteResult> {
        let messages_deleted = self.connection.execute(
            "DELETE FROM messages WHERE source = ?1",
            [CaptureSourceType::OfficialExport.as_str()],
        )?;
        let conversations_updated = self.connection.execute(
            r#"
            UPDATE conversations
               SET has_body = 0,
                   body_captured_at = NULL,
                   capture_status = ?1,
                   updated_at = ?2
             WHERE NOT EXISTS (
               SELECT 1
                 FROM messages m
                WHERE m.conversation_id = conversations.id
             )
               AND (has_body <> 0 OR body_captured_at IS NOT NULL)
            "#,
            params![CaptureStatus::TitleOnly.as_str(), Utc::now()],
        )?;

        Ok(OfficialImportBodyDeleteResult {
            conversations_updated,
            messages_deleted,
        })
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>> {
        self.search_with_filters(query, &SearchFilters::default(), limit)
    }

    pub fn search_with_filters(
        &self,
        query: &str,
        filters: &SearchFilters,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let mut results = self.search_fts(query, filters, limit)?;
        append_unique_results(
            &mut results,
            self.search_message_fts(query, filters, limit)?,
            limit,
        );

        if results.len() < limit {
            let fallback = self.search_like(query, filters, limit)?;
            append_unique_results(&mut results, fallback, limit);
        }

        Ok(results)
    }

    pub fn list_browsers(&self) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT browser
              FROM (
                SELECT browser
                  FROM conversations
                 WHERE trim(browser) <> ''
                UNION
                SELECT browser
                  FROM conversation_visits
                 WHERE trim(browser) <> ''
              )
             ORDER BY browser
            "#,
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut browsers = Vec::new();

        for row in rows {
            browsers.push(row?);
        }

        Ok(browsers)
    }

    pub fn list_capture_sources(&self) -> Result<Vec<CaptureSourceRecord>> {
        let mut statement = self.connection.prepare(
            r#"
            SELECT
              s.id,
              s.source_type,
              s.service,
              COALESCE(s.account_label, ''),
              COALESCE(s.workspace_label, ''),
              COALESCE(s.permission_scope, ''),
              s.last_captured_at,
              s.status,
              (
                SELECT COUNT(DISTINCT c.id)
                  FROM conversation_visits v
                  JOIN conversations c ON c.id = v.conversation_id
                 WHERE v.source = s.source_type
                   AND c.service = s.service
                   AND COALESCE(NULLIF(v.browser, ''), 'default') =
                       COALESCE(NULLIF(s.account_label, ''), 'default')
                   AND COALESCE(NULLIF(v.profile, ''), 'default') =
                       COALESCE(NULLIF(s.workspace_label, ''), 'default')
                   AND c.capture_status = ?1
              ) AS failed_conversation_count
              FROM capture_sources s
             ORDER BY
              s.last_captured_at IS NULL,
              s.last_captured_at DESC,
              s.source_type,
              s.service,
              s.account_label,
              s.workspace_label
            "#,
        )?;
        let mut rows = statement.query([CaptureStatus::Failed.as_str()])?;
        let mut records = Vec::new();

        while let Some(row) = rows.next()? {
            let source_type: String = row.get(1)?;
            let service: String = row.get(2)?;
            records.push(CaptureSourceRecord {
                id: row.get(0)?,
                source_type: CaptureSourceType::from_str(&source_type)
                    .with_context(|| format!("unknown capture source type: {source_type}"))?,
                service: Service::from_str(&service)
                    .with_context(|| format!("unknown capture source service: {service}"))?,
                account_label: row.get(3)?,
                workspace_label: row.get(4)?,
                permission_scope: row.get(5)?,
                last_captured_at: row.get(6)?,
                status: row.get(7)?,
                failed_conversation_count: row.get::<_, i64>(8)?.max(0) as usize,
            });
        }

        Ok(records)
    }

    pub fn index_status(&self) -> Result<IndexStatus> {
        Ok(IndexStatus {
            conversation_count: count_rows(&self.connection, "conversations")?,
            visit_count: count_rows(&self.connection, "conversation_visits")?,
            body_count: count_where(&self.connection, "conversations", "has_body <> 0")?,
            services: bucket_rows(
                &self.connection,
                "service",
                "conversations",
                "trim(service) <> ''",
            )?,
            browsers: visit_bucket_rows(&self.connection, "browser")?,
            profiles: visit_bucket_rows(&self.connection, "profile")?,
            capture_sources: bucket_rows(
                &self.connection,
                "source_type",
                "capture_sources",
                "trim(source_type) <> ''",
            )?,
            last_seen_at: max_datetime(&self.connection, "conversations", "last_seen_at")?,
            updated_at: max_datetime(&self.connection, "conversations", "updated_at")?,
        })
    }

    pub fn optimize_storage(&self) -> Result<()> {
        self.connection.execute_batch(
            r#"
            INSERT INTO conversations_fts(conversations_fts) VALUES('optimize');
            INSERT INTO messages_fts(messages_fts) VALUES('optimize');
            PRAGMA optimize;
            VACUUM;
            "#,
        )?;
        Ok(())
    }

    pub fn prune_older_than_days(&self, days: i64) -> Result<RetentionCleanupResult> {
        self.prune_before(Utc::now() - Duration::days(days))
    }

    pub fn prune_before(&self, cutoff: DateTime<Utc>) -> Result<RetentionCleanupResult> {
        let visits_deleted = self.connection.execute(
            r#"
            DELETE FROM conversation_visits
             WHERE conversation_id IN (
               SELECT id
                 FROM conversations
                WHERE last_seen_at < ?1
             )
            "#,
            params![cutoff],
        )?;
        let conversations_deleted = self.connection.execute(
            r#"
            DELETE FROM conversations
             WHERE last_seen_at < ?1
            "#,
            params![cutoff],
        )?;
        let orphan_visits_deleted = self.connection.execute(
            r#"
            DELETE FROM conversation_visits
             WHERE conversation_id NOT IN (
               SELECT id
                 FROM conversations
             )
            "#,
            [],
        )?;

        Ok(RetentionCleanupResult {
            conversations_deleted,
            visits_deleted: visits_deleted + orphan_visits_deleted,
        })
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
              capture_status TEXT NOT NULL DEFAULT 'title_only',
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

            CREATE TABLE IF NOT EXISTS messages (
              id TEXT PRIMARY KEY,
              conversation_id TEXT NOT NULL,
              service TEXT NOT NULL,
              role TEXT NOT NULL,
              message_index INTEGER NOT NULL,
              text TEXT NOT NULL,
              source TEXT NOT NULL,
              captured_at TEXT NOT NULL,
              updated_at TEXT NOT NULL,
              FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS messages_conversation_source_idx
              ON messages(conversation_id, source);

            CREATE TABLE IF NOT EXISTS capture_sources (
              id TEXT PRIMARY KEY,
              source_type TEXT NOT NULL,
              service TEXT NOT NULL,
              account_label TEXT,
              workspace_label TEXT,
              permission_scope TEXT,
              last_captured_at TEXT,
              status TEXT NOT NULL,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS capture_sources_source_type_idx
              ON capture_sources(source_type);

            INSERT INTO capture_sources (
              id, source_type, service, account_label, workspace_label,
              permission_scope, last_captured_at, status, created_at, updated_at
            )
            SELECT
              v.source || ':' || c.service || ':' ||
                replace(COALESCE(NULLIF(v.browser, ''), 'default'), ':', '_') || ':' ||
                replace(COALESCE(NULLIF(v.profile, ''), 'default'), ':', '_') AS id,
              v.source AS source_type,
              c.service AS service,
              v.browser AS account_label,
              v.profile AS workspace_label,
              CASE v.source
                WHEN 'browser_history' THEN 'local_browser_history'
                WHEN 'official_export' THEN 'user_file_import'
                ELSE v.source
              END AS permission_scope,
              MAX(v.visited_at) AS last_captured_at,
              'active' AS status,
              MIN(c.created_at) AS created_at,
              strftime('%Y-%m-%dT%H:%M:%fZ', 'now') AS updated_at
              FROM conversation_visits v
              JOIN conversations c ON c.id = v.conversation_id
             WHERE trim(v.source) <> ''
             GROUP BY v.source, c.service, v.browser, v.profile
            ON CONFLICT(id) DO UPDATE SET
              last_captured_at = CASE
                WHEN excluded.last_captured_at > capture_sources.last_captured_at
                THEN excluded.last_captured_at
                ELSE capture_sources.last_captured_at
              END,
              updated_at = excluded.updated_at;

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

            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
              text,
              service,
              role,
              content='messages',
              content_rowid='rowid'
            );

            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
              INSERT INTO messages_fts(rowid, text, service, role)
              VALUES (new.rowid, new.text, new.service, new.role);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
              INSERT INTO messages_fts(messages_fts, rowid, text, service, role)
              VALUES ('delete', old.rowid, old.text, old.service, old.role);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
              INSERT INTO messages_fts(messages_fts, rowid, text, service, role)
              VALUES ('delete', old.rowid, old.text, old.service, old.role);
              INSERT INTO messages_fts(rowid, text, service, role)
              VALUES (new.rowid, new.text, new.service, new.role);
            END;
            "#,
        )?;

        let added_capture_status = ensure_column(
            &self.connection,
            "conversations",
            "capture_status",
            "TEXT NOT NULL DEFAULT 'title_only'",
        )?;
        let fts_has_rows: Option<i64> = self
            .connection
            .query_row("SELECT rowid FROM conversations_fts LIMIT 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if added_capture_status || fts_has_rows.is_none() {
            self.connection.execute(
                "INSERT INTO conversations_fts(conversations_fts) VALUES('rebuild')",
                [],
            )?;
        }
        self.connection.execute(
            r#"
            UPDATE conversations
               SET capture_status = ?1
             WHERE has_body <> 0
               AND capture_status = ?2
            "#,
            params![
                CaptureStatus::Complete.as_str(),
                CaptureStatus::TitleOnly.as_str()
            ],
        )?;
        let messages_fts_has_rows: Option<i64> = self
            .connection
            .query_row("SELECT rowid FROM messages_fts LIMIT 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if messages_fts_has_rows.is_none() {
            self.connection.execute(
                "INSERT INTO messages_fts(messages_fts) VALUES('rebuild')",
                [],
            )?;
        }

        Ok(())
    }

    fn search_fts(
        &self,
        query: &str,
        filters: &SearchFilters,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let Some(fts_query) = to_fts_query(query) else {
            return Ok(Vec::new());
        };

        let filter_sql = filter_where_sql("c", filters);
        let sql = format!(
            r#"
            SELECT c.id, c.service, c.title, c.url, c.browser, c.profile, c.last_seen_at, c.has_body, c.capture_status
              FROM conversations_fts f
              JOIN conversations c ON c.rowid = f.rowid
             WHERE conversations_fts MATCH ?
               {filter_sql}
             ORDER BY rank, c.last_seen_at DESC
             LIMIT ?
            "#,
        );
        let mut values = filter_values(filters);
        values.insert(0, Value::Text(fts_query));
        values.push(Value::Integer(limit as i64));
        let mut statement = self.connection.prepare(&sql)?;

        let rows = statement.query_map(params_from_iter(values), search_result_from_row)?;
        rows_to_results(rows)
    }

    fn search_message_fts(
        &self,
        query: &str,
        filters: &SearchFilters,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let Some(fts_query) = to_fts_query(query) else {
            return Ok(Vec::new());
        };

        let filter_sql = filter_where_sql("c", filters);
        let sql = format!(
            r#"
            SELECT c.id, c.service, c.title, c.url, c.browser, c.profile, c.last_seen_at, c.has_body, c.capture_status
              FROM messages_fts f
              JOIN messages m ON m.rowid = f.rowid
              JOIN conversations c ON c.id = m.conversation_id
             WHERE messages_fts MATCH ?
               {filter_sql}
             ORDER BY rank, c.last_seen_at DESC
             LIMIT ?
            "#,
        );
        let mut values = filter_values(filters);
        values.insert(0, Value::Text(fts_query));
        values.push(Value::Integer(limit as i64));
        let mut statement = self.connection.prepare(&sql)?;

        let rows = statement.query_map(params_from_iter(values), search_result_from_row)?;
        rows_to_results(rows)
    }

    fn search_like(
        &self,
        query: &str,
        filters: &SearchFilters,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let terms = query_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }

        let mut where_clauses = Vec::with_capacity(terms.len());
        let mut values = Vec::with_capacity(terms.len() * 10 + 1);

        for term in terms {
            let patterns = like_patterns(&term);
            let mut pattern_clauses = Vec::with_capacity(patterns.len());

            for pattern in patterns {
                pattern_clauses.push(
                    "(c.title LIKE ? OR c.url LIKE ? OR c.service LIKE ? OR c.browser LIKE ? OR c.profile LIKE ? OR EXISTS (
                        SELECT 1
                          FROM messages m
                         WHERE m.conversation_id = c.id
                           AND m.text LIKE ?
                    ))"
                        .to_owned(),
                );
                for _ in 0..6 {
                    values.push(Value::Text(pattern.clone()));
                }
            }

            where_clauses.push(format!("({})", pattern_clauses.join(" OR ")));
        }

        values.extend(filter_values(filters));
        values.push(Value::Integer(limit as i64));
        let filter_sql = filter_where_sql("c", filters);
        let sql = format!(
            r#"
            SELECT c.id, c.service, c.title, c.url, c.browser, c.profile, c.last_seen_at, c.has_body, c.capture_status
              FROM conversations c
             WHERE {}
               {filter_sql}
             ORDER BY c.last_seen_at DESC
             LIMIT ?
            "#,
            where_clauses.join(" AND ")
        );
        let mut statement = self.connection.prepare(&sql)?;

        let rows = statement.query_map(params_from_iter(values), search_result_from_row)?;
        rows_to_results(rows)
    }
}

fn count_rows(connection: &Connection, table: &str) -> Result<usize> {
    count_where(connection, table, "1 = 1")
}

fn count_where(connection: &Connection, table: &str, condition: &str) -> Result<usize> {
    let sql = format!("SELECT COUNT(*) FROM {table} WHERE {condition}");
    let count = connection.query_row(&sql, [], |row| row.get::<_, i64>(0))?;
    Ok(count as usize)
}

fn bucket_rows(
    connection: &Connection,
    column: &str,
    table: &str,
    condition: &str,
) -> Result<Vec<IndexBucket>> {
    let sql = format!(
        r#"
        SELECT {column}, COUNT(*)
          FROM {table}
         WHERE {condition}
         GROUP BY {column}
         ORDER BY COUNT(*) DESC, {column}
        "#,
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([], |row| {
        let count: i64 = row.get(1)?;

        Ok(IndexBucket {
            label: row.get(0)?,
            count: count as usize,
        })
    })?;
    let mut buckets = Vec::new();

    for row in rows {
        buckets.push(row?);
    }

    Ok(buckets)
}

fn visit_bucket_rows(connection: &Connection, column: &str) -> Result<Vec<IndexBucket>> {
    let sql = format!(
        r#"
        SELECT {column}, COUNT(DISTINCT conversation_id)
          FROM conversation_visits
         WHERE trim({column}) <> ''
         GROUP BY {column}
         ORDER BY COUNT(DISTINCT conversation_id) DESC, {column}
        "#,
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([], |row| {
        let count: i64 = row.get(1)?;

        Ok(IndexBucket {
            label: row.get(0)?,
            count: count as usize,
        })
    })?;
    let mut buckets = Vec::new();

    for row in rows {
        buckets.push(row?);
    }

    Ok(buckets)
}

fn max_datetime(
    connection: &Connection,
    table: &str,
    column: &str,
) -> Result<Option<DateTime<Utc>>> {
    let sql = format!("SELECT MAX({column}) FROM {table}");
    connection
        .query_row(&sql, [], |row| row.get::<_, Option<DateTime<Utc>>>(0))
        .map_err(Into::into)
}

fn ensure_column(
    connection: &Connection,
    table: &str,
    column: &str,
    column_definition: &str,
) -> Result<bool> {
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([], |row| row.get::<_, String>(1))?;

    for row in rows {
        if row? == column {
            return Ok(false);
        }
    }

    let sql = format!("ALTER TABLE {table} ADD COLUMN {column} {column_definition}");
    connection.execute(&sql, [])?;
    Ok(true)
}

fn filter_where_sql(alias: &str, filters: &SearchFilters) -> String {
    let prefix = if alias.is_empty() {
        String::new()
    } else {
        format!("{alias}.")
    };
    let mut clauses = Vec::new();

    if !filters.services.is_empty() {
        clauses.push(format!(
            "{}service IN ({})",
            prefix,
            placeholders(filters.services.len())
        ));
    }

    if !filters.browsers.is_empty() {
        clauses.push(format!(
            "EXISTS (
                SELECT 1
                  FROM conversation_visits v
                 WHERE v.conversation_id = {prefix}id
                   AND v.browser IN ({})
            )",
            placeholders(filters.browsers.len())
        ));
    }

    if clauses.is_empty() {
        String::new()
    } else {
        format!("AND {}", clauses.join(" AND "))
    }
}

fn filter_values(filters: &SearchFilters) -> Vec<Value> {
    let mut values = Vec::with_capacity(filters.services.len() + filters.browsers.len());

    for service in &filters.services {
        values.push(Value::Text(service.as_str().to_owned()));
    }

    for browser in &filters.browsers {
        values.push(Value::Text(browser.clone()));
    }

    values
}

fn placeholders(count: usize) -> String {
    (0..count).map(|_| "?").collect::<Vec<_>>().join(", ")
}

fn capture_source_id(
    source_type: CaptureSourceType,
    service: Service,
    account_label: &str,
    workspace_label: &str,
) -> String {
    format!(
        "{}:{}:{}:{}",
        source_type.as_str(),
        service.as_str(),
        capture_source_id_part(account_label),
        capture_source_id_part(workspace_label)
    )
}

fn capture_source_id_part(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "default".to_owned()
    } else {
        trimmed.replace(':', "_")
    }
}

fn upsert_capture_source_on(
    connection: &Connection,
    source_type: CaptureSourceType,
    service: Service,
    account_label: &str,
    workspace_label: &str,
    permission_scope: &str,
    captured_at: DateTime<Utc>,
) -> Result<()> {
    let now = Utc::now();

    connection.execute(
        r#"
        INSERT INTO capture_sources (
          id, source_type, service, account_label, workspace_label,
          permission_scope, last_captured_at, status, created_at, updated_at
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5,
          ?6, ?7, ?8, ?9, ?9
        )
        ON CONFLICT(id) DO UPDATE SET
          last_captured_at = CASE
            WHEN excluded.last_captured_at > capture_sources.last_captured_at
            THEN excluded.last_captured_at
            ELSE capture_sources.last_captured_at
          END,
          status = excluded.status,
          updated_at = excluded.updated_at
        "#,
        params![
            capture_source_id(source_type, service, account_label, workspace_label),
            source_type.as_str(),
            service.as_str(),
            account_label,
            workspace_label,
            permission_scope,
            captured_at,
            CAPTURE_STATUS_ACTIVE,
            now,
        ],
    )?;

    Ok(())
}

fn upsert_conversation_on(connection: &Connection, record: &ConversationRecord) -> Result<()> {
    let now = Utc::now();

    upsert_capture_source_on(
        connection,
        CaptureSourceType::BrowserHistory,
        record.service,
        &record.browser,
        &record.profile,
        "local_browser_history",
        record.visited_at,
    )?;

    connection.execute(
        r#"
        INSERT INTO conversations (
          id, service, conversation_id, title, url, canonical_url,
          browser, profile, first_seen_at, last_seen_at, has_body, capture_status,
          created_at, updated_at
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, ?6,
          ?7, ?8, ?9, ?9, 0, ?10,
          ?11, ?11
        )
        ON CONFLICT(id) DO UPDATE SET
          title = CASE
            WHEN trim(excluded.title) = ''
            THEN conversations.title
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
            CaptureStatus::TitleOnly.as_str(),
            now,
        ],
    )?;

    connection.execute(
        r#"
        INSERT INTO conversation_visits (
          id, conversation_id, browser, profile, visited_at, source
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, ?6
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
            CaptureSourceType::BrowserHistory.as_str(),
        ],
    )?;

    Ok(())
}

fn conversation_exists_on(connection: &Connection, id: &str) -> Result<bool> {
    let exists: i64 = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
        params![id],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

fn captured_from_official_conversation(
    conversation: &OfficialImportConversation,
) -> CapturedConversation {
    let messages = conversation
        .messages
        .iter()
        .map(|message| CapturedMessage {
            role: message.role.clone(),
            message_index: message.message_index,
            text: message.text.clone(),
            created_at: message.created_at,
        })
        .collect::<Vec<_>>();

    CapturedConversation {
        id: conversation.id.clone(),
        service: conversation.service,
        conversation_id: conversation.conversation_id.clone(),
        title: conversation.title.clone(),
        url: conversation.url.clone(),
        canonical_url: conversation.canonical_url.clone(),
        captured_at: conversation.exported_at,
        capture_status: if messages
            .iter()
            .any(|message| !message.text.trim().is_empty())
        {
            CaptureStatus::Complete
        } else {
            CaptureStatus::TitleOnly
        },
        source: CaptureSourceDescriptor {
            source_type: CaptureSourceType::OfficialExport,
            account_label: "Official export".to_owned(),
            workspace_label: conversation.service.display_name().to_owned(),
            permission_scope: "user_file_import".to_owned(),
        },
        messages,
    }
}

fn upsert_captured_conversation_on(
    connection: &Connection,
    conversation: &CapturedConversation,
) -> Result<()> {
    let now = Utc::now();
    let has_body = conversation
        .messages
        .iter()
        .any(|message| !message.text.trim().is_empty());

    upsert_capture_source_on(
        connection,
        conversation.source.source_type,
        conversation.service,
        &conversation.source.account_label,
        &conversation.source.workspace_label,
        &conversation.source.permission_scope,
        conversation.captured_at,
    )?;

    connection.execute(
        r#"
        INSERT INTO conversations (
          id, service, conversation_id, title, url, canonical_url,
          browser, profile, first_seen_at, last_seen_at, body_captured_at, has_body, capture_status,
          created_at, updated_at
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, ?6,
          ?7, ?8, ?9, ?9, ?10, ?11, ?12,
          ?13, ?13
        )
        ON CONFLICT(id) DO UPDATE SET
          title = CASE
            WHEN trim(excluded.title) = ''
            THEN conversations.title
            ELSE excluded.title
          END,
          url = excluded.url,
          canonical_url = excluded.canonical_url,
          browser = CASE
            WHEN trim(conversations.browser) = ''
            THEN excluded.browser
            ELSE conversations.browser
          END,
          profile = CASE
            WHEN trim(conversations.profile) = ''
            THEN excluded.profile
            ELSE conversations.profile
          END,
          first_seen_at = CASE
            WHEN excluded.first_seen_at < conversations.first_seen_at
            THEN excluded.first_seen_at
            ELSE conversations.first_seen_at
          END,
          last_seen_at = CASE
            WHEN excluded.last_seen_at > conversations.last_seen_at
            THEN excluded.last_seen_at
            ELSE conversations.last_seen_at
          END,
          body_captured_at = CASE
            WHEN excluded.has_body <> 0
            THEN excluded.body_captured_at
            ELSE conversations.body_captured_at
          END,
          has_body = CASE
            WHEN excluded.has_body <> 0
            THEN 1
            ELSE conversations.has_body
          END,
          capture_status = CASE
            WHEN excluded.capture_status <> 'title_only'
            THEN excluded.capture_status
            ELSE conversations.capture_status
          END,
          updated_at = excluded.updated_at
        "#,
        params![
            &conversation.id,
            conversation.service.as_str(),
            conversation.conversation_id.as_deref(),
            &conversation.title,
            &conversation.url,
            &conversation.canonical_url,
            &conversation.source.account_label,
            &conversation.source.workspace_label,
            conversation.captured_at,
            if has_body { Some(now) } else { None },
            if has_body { 1 } else { 0 },
            conversation.capture_status.as_str(),
            now,
        ],
    )?;

    connection.execute(
        r#"
        INSERT INTO conversation_visits (
          id, conversation_id, browser, profile, visited_at, source
        ) VALUES (
          ?1, ?2, ?3, ?4, ?5, ?6
        )
        ON CONFLICT(id) DO UPDATE SET
          visited_at = excluded.visited_at
        "#,
        params![
            format!(
                "{}:{}",
                conversation.id,
                conversation.source.source_type.as_str()
            ),
            &conversation.id,
            &conversation.source.account_label,
            &conversation.source.workspace_label,
            conversation.captured_at,
            conversation.source.source_type.as_str(),
        ],
    )?;

    Ok(())
}

fn upsert_captured_messages_on(
    connection: &Connection,
    conversation: &CapturedConversation,
) -> Result<MessageImportResult> {
    let source_type = conversation.source.source_type.as_str();
    let replaced = connection.execute(
        "DELETE FROM messages WHERE conversation_id = ?1 AND source = ?2",
        params![&conversation.id, source_type],
    )?;

    let now = Utc::now();
    let mut inserted = 0;

    for message in &conversation.messages {
        let text = message.text.trim();
        if text.is_empty() {
            continue;
        }

        connection.execute(
            r#"
            INSERT INTO messages (
              id, conversation_id, service, role, message_index, text,
              source, captured_at, updated_at
            ) VALUES (
              ?1, ?2, ?3, ?4, ?5, ?6,
              ?7, ?8, ?9
            )
            ON CONFLICT(id) DO UPDATE SET
              role = excluded.role,
              message_index = excluded.message_index,
              text = excluded.text,
              captured_at = excluded.captured_at,
              updated_at = excluded.updated_at
            "#,
            params![
                format!(
                    "{}:{}:{}",
                    conversation.id, source_type, message.message_index
                ),
                &conversation.id,
                conversation.service.as_str(),
                &message.role,
                message.message_index as i64,
                text,
                source_type,
                message.created_at.unwrap_or(conversation.captured_at),
                now,
            ],
        )?;
        inserted += 1;
    }

    Ok(MessageImportResult { inserted, replaced })
}

pub fn default_database_path() -> PathBuf {
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library/Application Support/ai-chat-history-search/history.sqlite3");
    }

    PathBuf::from("history.sqlite3")
}

fn to_fts_query(query: &str) -> Option<String> {
    let terms = query_terms(query)
        .into_iter()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|term| term.trim_matches('"'))
        .filter(|term| !term.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn like_patterns(term: &str) -> Vec<String> {
    let mut patterns = vec![format!("%{term}%")];

    if should_use_japanese_ordered_pattern(term) {
        patterns.push(format!(
            "%{}%",
            term.chars()
                .map(|character| character.to_string())
                .collect::<Vec<_>>()
                .join("%")
        ));
    }

    patterns
}

fn should_use_japanese_ordered_pattern(term: &str) -> bool {
    let character_count = term.chars().count();

    (2..=16).contains(&character_count) && term.chars().any(is_japanese_search_character)
}

fn is_japanese_search_character(character: char) -> bool {
    matches!(
        character,
        '\u{3040}'..='\u{309f}'
            | '\u{30a0}'..='\u{30ff}'
            | '\u{3400}'..='\u{9fff}'
            | '\u{ff66}'..='\u{ff9d}'
    )
}

fn append_unique_results(
    results: &mut Vec<SearchResult>,
    additional: Vec<SearchResult>,
    limit: usize,
) {
    for result in additional {
        if results.iter().all(|existing| existing.id != result.id) {
            results.push(result);
        }

        if results.len() >= limit {
            break;
        }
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
    let capture_status: String = row.get(8)?;

    Ok(SearchResult {
        id: row.get(0)?,
        service: Service::from_str(&service).unwrap_or(Service::ChatGpt),
        title: row.get(2)?,
        url: row.get(3)?,
        browser: row.get(4)?,
        profile: row.get(5)?,
        last_seen_at,
        has_body: has_body != 0,
        capture_status: CaptureStatus::from_str(&capture_status)
            .unwrap_or(CaptureStatus::TitleOnly),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::model::{ConversationRecord, OfficialImportConversation, OfficialImportMessage};

    #[test]
    fn search_finds_japanese_title_substring() -> Result<()> {
        let db = TempDb::new("japanese-substring");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation(
            "chatgpt:contract",
            Service::ChatGpt,
            "契約書レビューの相談",
            "https://chatgpt.com/c/contract",
        ))?;

        let results = store.search("契約", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "契約書レビューの相談");
        Ok(())
    }

    #[test]
    fn search_finds_japanese_title_when_query_skips_inserted_characters() -> Result<()> {
        let db = TempDb::new("japanese-ordered-fallback");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation(
            "chatgpt:contract-review",
            Service::ChatGpt,
            "契約書レビューの相談",
            "https://chatgpt.com/c/contract-review",
        ))?;

        let results = store.search("契約レビュー", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "契約書レビューの相談");
        Ok(())
    }

    #[test]
    fn search_matches_service_and_japanese_title_terms() -> Result<()> {
        let db = TempDb::new("service-and-japanese");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation(
            "claude:requirements",
            Service::Claude,
            "要件定義レビュー",
            "https://claude.ai/chat/requirements",
        ))?;

        let results = store.search("Claude 要件定義", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].service, Service::Claude);
        assert_eq!(results[0].title, "要件定義レビュー");
        Ok(())
    }

    #[test]
    fn search_filters_by_service_and_browser_before_limit() -> Result<()> {
        let db = TempDb::new("service-browser-filter");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_with_browser(
            "chatgpt:design",
            Service::ChatGpt,
            "設計レビュー",
            "https://chatgpt.com/c/design",
            "Chrome",
        ))?;
        store.upsert_conversation(&conversation_with_browser(
            "claude:design",
            Service::Claude,
            "設計レビュー",
            "https://claude.ai/chat/design",
            "Arc",
        ))?;

        let results = store.search_with_filters(
            "設計",
            &SearchFilters {
                services: vec![Service::Claude],
                browsers: vec!["Arc".to_owned()],
            },
            1,
        )?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "claude:design");
        Ok(())
    }

    #[test]
    fn list_browsers_returns_distinct_sorted_names() -> Result<()> {
        let db = TempDb::new("browser-list");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_with_browser(
            "chatgpt:arc",
            Service::ChatGpt,
            "Arcの会話",
            "https://chatgpt.com/c/arc",
            "Arc",
        ))?;
        store.upsert_conversation(&conversation_with_browser(
            "chatgpt:chrome",
            Service::ChatGpt,
            "Chromeの会話",
            "https://chatgpt.com/c/chrome",
            "Chrome",
        ))?;
        store.upsert_conversation(&conversation_with_browser(
            "claude:arc",
            Service::Claude,
            "Arcの別会話",
            "https://claude.ai/chat/arc",
            "Arc",
        ))?;

        assert_eq!(store.list_browsers()?, vec!["Arc", "Chrome"]);
        Ok(())
    }

    #[test]
    fn browser_filter_matches_any_visit_source_for_merged_conversation() -> Result<()> {
        let db = TempDb::new("merged-browser-filter");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:shared",
            Service::ChatGpt,
            "共有した設計相談",
            "https://chatgpt.com/c/shared",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 14, 12, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:shared",
            Service::ChatGpt,
            "共有した設計相談",
            "https://chatgpt.com/c/shared",
            "Arc",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 12, 0, 0).unwrap(),
        ))?;

        let results = store.search_with_filters(
            "設計",
            &SearchFilters {
                services: Vec::new(),
                browsers: vec!["Chrome".to_owned()],
            },
            10,
        )?;
        let status = store.index_status()?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "chatgpt:shared");
        assert_eq!(store.list_browsers()?, vec!["Arc", "Chrome"]);
        assert_eq!(status.browsers.len(), 2);
        assert!(status
            .browsers
            .iter()
            .any(|bucket| bucket.label == "Chrome" && bucket.count == 1));
        assert!(status
            .browsers
            .iter()
            .any(|bucket| bucket.label == "Arc" && bucket.count == 1));
        Ok(())
    }

    #[test]
    fn browser_history_upsert_registers_capture_source() -> Result<()> {
        let db = TempDb::new("browser-history-capture-source");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:capture-source",
            Service::ChatGpt,
            "取得元を記録する会話",
            "https://chatgpt.com/c/capture-source",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 12, 0, 0).unwrap(),
        ))?;

        let status = store.index_status()?;
        let results = store.search("取得元", 10)?;

        assert_eq!(status.capture_sources.len(), 1);
        assert_eq!(
            status.capture_sources[0].label,
            CaptureSourceType::BrowserHistory.as_str()
        );
        assert_eq!(status.capture_sources[0].count, 1);
        assert_eq!(results[0].capture_status, CaptureStatus::TitleOnly);
        Ok(())
    }

    #[test]
    fn migration_backfills_capture_sources_from_existing_visits() -> Result<()> {
        let db = TempDb::new("capture-source-backfill");
        let connection = Connection::open(db.path())?;
        let visited_at = Utc.with_ymd_and_hms(2026, 5, 15, 12, 0, 0).unwrap();

        connection.execute_batch(
            r#"
            CREATE TABLE conversations (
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

            CREATE TABLE conversation_visits (
              id TEXT PRIMARY KEY,
              conversation_id TEXT NOT NULL,
              browser TEXT NOT NULL,
              profile TEXT NOT NULL,
              visited_at TEXT NOT NULL,
              source TEXT NOT NULL,
              FOREIGN KEY (conversation_id) REFERENCES conversations(id)
            );
            "#,
        )?;
        connection.execute(
            r#"
            INSERT INTO conversations (
              id, service, conversation_id, title, url, canonical_url,
              browser, profile, first_seen_at, last_seen_at, has_body,
              created_at, updated_at
            ) VALUES (
              ?1, ?2, ?3, ?4, ?5, ?6,
              ?7, ?8, ?9, ?9, 1,
              ?9, ?9
            )
            "#,
            rusqlite::params![
                "chatgpt:legacy",
                Service::ChatGpt.as_str(),
                "legacy",
                "既存DBの会話",
                "https://chatgpt.com/c/legacy",
                "https://chatgpt.com/c/legacy",
                "Chrome",
                "Default",
                visited_at,
            ],
        )?;
        connection.execute(
            r#"
            INSERT INTO conversation_visits (
              id, conversation_id, browser, profile, visited_at, source
            ) VALUES (
              ?1, ?2, ?3, ?4, ?5, ?6
            )
            "#,
            rusqlite::params![
                "legacy-visit",
                "chatgpt:legacy",
                "Chrome",
                "Default",
                visited_at,
                CaptureSourceType::BrowserHistory.as_str(),
            ],
        )?;
        drop(connection);

        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let status = store.index_status()?;
        let results = store.search("既存DB", 10)?;

        assert_eq!(status.capture_sources.len(), 1);
        assert_eq!(
            status.capture_sources[0].label,
            CaptureSourceType::BrowserHistory.as_str()
        );
        assert_eq!(status.capture_sources[0].count, 1);
        assert_eq!(results[0].capture_status, CaptureStatus::Complete);
        Ok(())
    }

    #[test]
    fn upsert_updates_title_from_newer_visit_for_same_conversation() -> Result<()> {
        let db = TempDb::new("title-update");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:title",
            Service::ChatGpt,
            "最初のタイトル",
            "https://chatgpt.com/c/title",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 14, 12, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:title",
            Service::ChatGpt,
            "新しいタイトル",
            "https://chatgpt.com/c/title",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 12, 0, 0).unwrap(),
        ))?;

        let results = store.search("新しい", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "新しいタイトル");
        Ok(())
    }

    #[test]
    fn upsert_keeps_existing_title_when_newer_visit_title_is_blank() -> Result<()> {
        let db = TempDb::new("blank-title-update");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:blank-title",
            Service::ChatGpt,
            "最初のタイトル",
            "https://chatgpt.com/c/blank-title",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 14, 12, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:blank-title",
            Service::ChatGpt,
            "   ",
            "https://chatgpt.com/c/blank-title",
            "Arc",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 12, 0, 0).unwrap(),
        ))?;

        let results = store.search("最初", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "最初のタイトル");
        assert_eq!(results[0].browser, "Arc");
        Ok(())
    }

    #[test]
    fn optimize_storage_keeps_index_searchable() -> Result<()> {
        let db = TempDb::new("optimize-storage");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation(
            "chatgpt:optimize",
            Service::ChatGpt,
            "最適化後も検索できる会話",
            "https://chatgpt.com/c/optimize",
        ))?;

        store.optimize_storage()?;
        let results = store.search("最適化", 10)?;

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "chatgpt:optimize");
        Ok(())
    }

    #[test]
    fn prune_before_removes_old_conversations_and_keeps_newer_ones_searchable() -> Result<()> {
        let db = TempDb::new("retention-prune");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:old",
            Service::ChatGpt,
            "古い会話",
            "https://chatgpt.com/c/old",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 4, 1, 0, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:new",
            Service::ChatGpt,
            "新しい会話",
            "https://chatgpt.com/c/new",
            "Chrome",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        ))?;

        let result = store.prune_before(Utc.with_ymd_and_hms(2026, 4, 15, 0, 0, 0).unwrap())?;
        let old_results = store.search("古い", 10)?;
        let new_results = store.search("新しい", 10)?;
        let status = store.index_status()?;

        assert_eq!(result.conversations_deleted, 1);
        assert_eq!(result.visits_deleted, 1);
        assert!(old_results.is_empty());
        assert_eq!(new_results.len(), 1);
        assert_eq!(status.conversation_count, 1);
        assert_eq!(status.visit_count, 1);
        Ok(())
    }

    #[test]
    fn official_import_marks_body_and_searches_message_text() -> Result<()> {
        let db = TempDb::new("official-import-search");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let summary = store.import_official_conversations(&[official_conversation(
            "chatgpt:exported",
            Service::ChatGpt,
            "OAuth相談",
            "https://chatgpt.com/c/exported",
            "リフレッシュトークンのローテーションを確認したい",
        )])?;

        let results = store.search("ローテーション", 10)?;
        let status = store.index_status()?;

        assert_eq!(summary.conversations_created, 1);
        assert_eq!(summary.conversations_updated, 0);
        assert_eq!(summary.messages_replaced, 0);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "chatgpt:exported");
        assert!(results[0].has_body);
        assert_eq!(results[0].capture_status, CaptureStatus::Complete);
        assert_eq!(status.body_count, 1);
        assert_eq!(status.visit_count, 1);
        assert_eq!(status.browsers[0].label, "Official export");
        assert_eq!(
            status.capture_sources[0].label,
            CaptureSourceType::OfficialExport.as_str()
        );
        assert_eq!(status.capture_sources[0].count, 1);
        Ok(())
    }

    #[test]
    fn captured_import_saves_partial_browser_trace_conversation() -> Result<()> {
        let db = TempDb::new("captured-import-browser-trace");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let summary = store.import_captured_conversations(&[captured_conversation(
            "claude:trace",
            Service::Claude,
            "Browser Traceの会話",
            "https://claude.ai/chat/trace",
            CaptureSourceType::BrowserTrace,
            CaptureStatus::Partial,
            "表示中DOMから取得した本文",
        )])?;

        let results = store.search("表示中DOM", 10)?;
        let status = store.index_status()?;

        assert_eq!(summary.conversations_created, 1);
        assert_eq!(summary.messages_imported, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].capture_status, CaptureStatus::Partial);
        assert!(results[0].has_body);
        assert!(status.capture_sources.iter().any(|bucket| bucket.label
            == CaptureSourceType::BrowserTrace.as_str()
            && bucket.count == 1));
        Ok(())
    }

    #[test]
    fn captured_import_saves_web_session_capture_source() -> Result<()> {
        let db = TempDb::new("captured-import-web-session-capture");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let summary = store.import_captured_conversations(&[captured_conversation(
            "chatgpt:web-session",
            Service::ChatGpt,
            "Enterprise Web Session",
            "https://chatgpt.com/c/web-session",
            CaptureSourceType::WebSessionCapture,
            CaptureStatus::Complete,
            "Enterprise会話をWeb Session Captureで保存した本文",
        )])?;

        let results = store.search("Session Capture", 10)?;
        let status = store.index_status()?;

        assert_eq!(summary.conversations_created, 1);
        assert_eq!(summary.messages_imported, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].capture_status, CaptureStatus::Complete);
        assert!(status.capture_sources.iter().any(|bucket| bucket.label
            == CaptureSourceType::WebSessionCapture.as_str()
            && bucket.count == 1));
        Ok(())
    }

    #[test]
    fn list_capture_sources_includes_last_capture_and_failures() -> Result<()> {
        let db = TempDb::new("capture-source-details");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.import_captured_conversations(&[
            captured_conversation(
                "chatgpt:web-session-ok",
                Service::ChatGpt,
                "Web Session成功",
                "https://chatgpt.com/c/web-session-ok",
                CaptureSourceType::WebSessionCapture,
                CaptureStatus::Complete,
                "保存できた本文",
            ),
            captured_conversation(
                "chatgpt:web-session-failed",
                Service::ChatGpt,
                "Web Session失敗",
                "https://chatgpt.com/c/web-session-failed",
                CaptureSourceType::WebSessionCapture,
                CaptureStatus::Failed,
                "失敗扱いの本文",
            ),
        ])?;

        let sources = store.list_capture_sources()?;

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].source_type, CaptureSourceType::WebSessionCapture);
        assert_eq!(sources[0].service, Service::ChatGpt);
        assert_eq!(sources[0].status, "active");
        assert_eq!(
            sources[0].last_captured_at,
            Some(Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap())
        );
        assert_eq!(sources[0].failed_conversation_count, 1);
        Ok(())
    }

    #[test]
    fn list_capture_sources_rejects_unknown_source_type() -> Result<()> {
        let db = TempDb::new("capture-source-invalid-type");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let now = Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap();
        store.connection.execute(
            r#"
            INSERT INTO capture_sources (
              id, source_type, service, account_label, workspace_label,
              permission_scope, last_captured_at, status, created_at, updated_at
            ) VALUES (
              ?1, ?2, ?3, ?4, ?5,
              ?6, ?7, ?8, ?7, ?7
            )
            "#,
            rusqlite::params![
                "unknown:chatgpt:default:default",
                "unknown_source",
                Service::ChatGpt.as_str(),
                "default",
                "default",
                "current_user_visible",
                now,
                CAPTURE_STATUS_ACTIVE,
            ],
        )?;

        let error = store.list_capture_sources().unwrap_err();

        assert!(error
            .to_string()
            .contains("unknown capture source type: unknown_source"));
        Ok(())
    }

    #[test]
    fn list_capture_sources_rejects_unknown_service() -> Result<()> {
        let db = TempDb::new("capture-source-invalid-service");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        let now = Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap();
        store.connection.execute(
            r#"
            INSERT INTO capture_sources (
              id, source_type, service, account_label, workspace_label,
              permission_scope, last_captured_at, status, created_at, updated_at
            ) VALUES (
              ?1, ?2, ?3, ?4, ?5,
              ?6, ?7, ?8, ?7, ?7
            )
            "#,
            rusqlite::params![
                "web_session_capture:unknown:default:default",
                CaptureSourceType::WebSessionCapture.as_str(),
                "unknown_service",
                "default",
                "default",
                "current_user_visible",
                now,
                CAPTURE_STATUS_ACTIVE,
            ],
        )?;

        let error = store.list_capture_sources().unwrap_err();

        assert!(error
            .to_string()
            .contains("unknown capture source service: unknown_service"));
        Ok(())
    }

    #[test]
    fn official_import_reports_updated_conversations_and_replaced_messages() -> Result<()> {
        let db = TempDb::new("official-import-diff-summary");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.import_official_conversations(&[official_conversation(
            "chatgpt:diff",
            Service::ChatGpt,
            "差分表示の会話",
            "https://chatgpt.com/c/diff",
            "最初の本文",
        )])?;

        let summary = store.import_official_conversations(&[official_conversation(
            "chatgpt:diff",
            Service::ChatGpt,
            "差分表示の会話",
            "https://chatgpt.com/c/diff",
            "更新後の本文",
        )])?;
        let old_results = store.search("最初の本文", 10)?;
        let new_results = store.search("更新後の本文", 10)?;

        assert_eq!(summary.conversations_created, 0);
        assert_eq!(summary.conversations_updated, 1);
        assert_eq!(summary.messages_imported, 1);
        assert_eq!(summary.messages_replaced, 1);
        assert!(old_results.is_empty());
        assert_eq!(new_results.len(), 1);
        Ok(())
    }

    #[test]
    fn delete_official_export_bodies_removes_messages_but_keeps_conversation() -> Result<()> {
        let db = TempDb::new("official-import-body-delete");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.import_official_conversations(&[official_conversation(
            "chatgpt:delete-body",
            Service::ChatGpt,
            "本文削除の会話",
            "https://chatgpt.com/c/delete-body",
            "この本文だけ削除される",
        )])?;

        let result = store.delete_official_export_bodies()?;
        let body_results = store.search("削除される", 10)?;
        let title_results = store.search("本文削除", 10)?;
        let status = store.index_status()?;

        assert_eq!(result.messages_deleted, 1);
        assert_eq!(result.conversations_updated, 1);
        assert!(body_results.is_empty());
        assert_eq!(title_results.len(), 1);
        assert!(!title_results[0].has_body);
        assert_eq!(title_results[0].capture_status, CaptureStatus::TitleOnly);
        assert_eq!(status.conversation_count, 1);
        assert_eq!(status.body_count, 0);
        Ok(())
    }

    #[test]
    fn prune_before_removes_imported_messages_with_conversation() -> Result<()> {
        let db = TempDb::new("official-import-prune");
        let mut store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.import_official_conversations(&[official_conversation_at(
            "chatgpt:old-export",
            Service::ChatGpt,
            "古いエクスポート",
            "https://chatgpt.com/c/old-export",
            "本文も削除される",
            Utc.with_ymd_and_hms(2026, 4, 1, 0, 0, 0).unwrap(),
        )])?;

        let result = store.prune_before(Utc.with_ymd_and_hms(2026, 4, 15, 0, 0, 0).unwrap())?;
        let results = store.search("削除", 10)?;

        assert_eq!(result.conversations_deleted, 1);
        assert!(results.is_empty());
        Ok(())
    }

    #[test]
    fn index_status_summarizes_stored_conversations() -> Result<()> {
        let db = TempDb::new("index-status");
        let store = ConversationStore::open(&ConnectionOptions { path: db.path() })?;
        store.upsert_conversation(&conversation_at(
            "chatgpt:chrome",
            Service::ChatGpt,
            "Chromeの会話",
            "https://chatgpt.com/c/chrome",
            "Chrome",
            "Profile 2",
            Utc.with_ymd_and_hms(2026, 5, 14, 12, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "claude:arc",
            Service::Claude,
            "Arcの会話",
            "https://claude.ai/chat/arc",
            "Arc",
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 8, 0, 0).unwrap(),
        ))?;
        store.upsert_conversation(&conversation_at(
            "gemini:chrome",
            Service::Gemini,
            "Chromeの別会話",
            "https://gemini.google.com/app/chrome",
            "Chrome",
            "Profile 2",
            Utc.with_ymd_and_hms(2026, 5, 16, 9, 30, 0).unwrap(),
        ))?;

        let status = store.index_status()?;

        assert_eq!(status.conversation_count, 3);
        assert_eq!(status.visit_count, 3);
        assert_eq!(status.body_count, 0);
        assert_eq!(status.services[0].label, "chatgpt");
        assert_eq!(status.browsers[0].label, "Chrome");
        assert_eq!(status.browsers[0].count, 2);
        assert_eq!(status.profiles[0].label, "Profile 2");
        assert_eq!(status.profiles[0].count, 2);
        assert_eq!(
            status.last_seen_at,
            Some(Utc.with_ymd_and_hms(2026, 5, 16, 9, 30, 0).unwrap())
        );
        assert!(status.updated_at.is_some());
        Ok(())
    }

    fn conversation(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
    ) -> ConversationRecord {
        conversation_with_browser(id, service, title, canonical_url, "TestBrowser")
    }

    fn conversation_with_browser(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
        browser: &str,
    ) -> ConversationRecord {
        conversation_at(
            id,
            service,
            title,
            canonical_url,
            browser,
            "Default",
            Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap(),
        )
    }

    fn conversation_at(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
        browser: &str,
        profile: &str,
        visited_at: DateTime<Utc>,
    ) -> ConversationRecord {
        ConversationRecord {
            id: id.to_owned(),
            service,
            conversation_id: Some(id.split(':').nth(1).unwrap_or(id).to_owned()),
            title: title.to_owned(),
            url: canonical_url.to_owned(),
            canonical_url: canonical_url.to_owned(),
            browser: browser.to_owned(),
            profile: profile.to_owned(),
            visited_at,
        }
    }

    fn official_conversation(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
        text: &str,
    ) -> OfficialImportConversation {
        official_conversation_at(
            id,
            service,
            title,
            canonical_url,
            text,
            Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap(),
        )
    }

    fn official_conversation_at(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
        text: &str,
        exported_at: DateTime<Utc>,
    ) -> OfficialImportConversation {
        OfficialImportConversation {
            id: id.to_owned(),
            service,
            conversation_id: Some(id.split(':').nth(1).unwrap_or(id).to_owned()),
            title: title.to_owned(),
            url: canonical_url.to_owned(),
            canonical_url: canonical_url.to_owned(),
            exported_at,
            messages: vec![OfficialImportMessage {
                role: "user".to_owned(),
                message_index: 0,
                text: text.to_owned(),
                created_at: Some(exported_at),
            }],
        }
    }

    fn captured_conversation(
        id: &str,
        service: Service,
        title: &str,
        canonical_url: &str,
        source_type: CaptureSourceType,
        capture_status: CaptureStatus,
        text: &str,
    ) -> CapturedConversation {
        let captured_at = Utc.with_ymd_and_hms(2026, 5, 15, 0, 0, 0).unwrap();

        CapturedConversation {
            id: id.to_owned(),
            service,
            conversation_id: Some(id.split(':').nth(1).unwrap_or(id).to_owned()),
            title: title.to_owned(),
            url: canonical_url.to_owned(),
            canonical_url: canonical_url.to_owned(),
            captured_at,
            capture_status,
            source: CaptureSourceDescriptor {
                source_type,
                account_label: source_type.as_str().to_owned(),
                workspace_label: service.display_name().to_owned(),
                permission_scope: "test_capture".to_owned(),
            },
            messages: vec![CapturedMessage {
                role: "user".to_owned(),
                message_index: 0,
                text: text.to_owned(),
                created_at: Some(captured_at),
            }],
        }
    }

    struct TempDb {
        path: PathBuf,
    }

    impl TempDb {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "ai-chat-history-{name}-{}-{}.sqlite3",
                std::process::id(),
                Utc::now().timestamp_nanos_opt().unwrap_or_default()
            ));
            Self { path }
        }

        fn path(&self) -> PathBuf {
            self.path.clone()
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

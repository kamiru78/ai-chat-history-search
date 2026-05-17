import React, { FormEvent, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import "./styles.css";

type Service = "chatgpt" | "claude" | "gemini";
type CaptureStatus = "title_only" | "partial" | "complete" | "failed";

type SearchResult = {
  id: string;
  service: Service;
  title: string;
  url: string;
  browser: string;
  profile: string;
  last_seen_at: string;
  has_body: boolean;
  capture_status: CaptureStatus;
};

type ScanResponse = {
  scanned: number;
  stored: number;
  database_path: string;
};

type FilterOptions = {
  browsers: string[];
};

type DeleteDatabaseResponse = {
  database_path: string;
  removed_files: string[];
};

type OptimizeDatabaseResponse = {
  database_path: string;
  before_bytes: number;
  after_bytes: number;
};

type RetentionCleanupResponse = {
  database_path: string;
  conversations_deleted: number;
  visits_deleted: number;
};

type OfficialImportResponse = {
  database_path: string;
  files_processed: number;
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type OfficialImportPreviewResponse = {
  files_processed: number;
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type BrowserTraceImportResponse = {
  database_path: string;
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type BrowserTracePreviewResponse = {
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type BrowserTraceCaptureScriptResponse = {
  script: string;
  target_hosts: string[];
};

type DeleteOfficialImportBodiesResponse = {
  database_path: string;
  conversations_updated: number;
  messages_deleted: number;
};

type IndexBucket = {
  label: string;
  count: number;
};

type IndexStatus = {
  database_path: string;
  conversation_count: number;
  visit_count: number;
  body_count: number;
  services: IndexBucket[];
  browsers: IndexBucket[];
  profiles: IndexBucket[];
  capture_sources: IndexBucket[];
  last_seen_at: string | null;
  updated_at: string | null;
};

type ErrorLogEntry = {
  id: string;
  occurredAt: string;
  source: string;
  message: string;
};

const serviceLabel: Record<Service, string> = {
  chatgpt: "ChatGPT",
  claude: "Claude",
  gemini: "Gemini",
};
const sourceLabel: Record<string, string> = {
  browser_history: "ブラウザ履歴",
  official_export: "公式エクスポート",
  browser_extension: "ブラウザ拡張",
  browser_trace: "Browser Trace",
  admin_export: "管理者エクスポート",
  app_local_data: "アプリローカル",
};
const captureStatusLabel: Record<CaptureStatus, string> = {
  title_only: "タイトルのみ",
  partial: "部分取得",
  complete: "本文取得済み",
  failed: "取得失敗",
};
const retentionDaysStorageKey = "ai-chat-history.retentionDays";

function App() {
  const searchInputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchResult[]>([]);
  const [status, setStatus] = useState("検索語を入力してください");
  const [isBusy, setIsBusy] = useState(false);
  const [selectedServices, setSelectedServices] = useState<Service[]>([]);
  const [selectedBrowsers, setSelectedBrowsers] = useState<string[]>([]);
  const [browserOptions, setBrowserOptions] = useState<string[]>([]);
  const [indexStatus, setIndexStatus] = useState<IndexStatus | null>(null);
  const [errorLog, setErrorLog] = useState<ErrorLogEntry[]>([]);
  const [retentionDays, setRetentionDays] = useState(
    () => window.localStorage.getItem(retentionDaysStorageKey) ?? "0",
  );
  const [officialExportPath, setOfficialExportPath] = useState("");
  const [officialExportPreview, setOfficialExportPreview] =
    useState<OfficialImportPreviewResponse | null>(null);
  const [browserTracePath, setBrowserTracePath] = useState("");
  const [browserTracePreview, setBrowserTracePreview] =
    useState<BrowserTracePreviewResponse | null>(null);
  const [traceCaptureService, setTraceCaptureService] = useState<Service>("chatgpt");
  const [traceCaptureAccountLabel, setTraceCaptureAccountLabel] = useState("");
  const [traceCaptureWorkspaceLabel, setTraceCaptureWorkspaceLabel] = useState("");
  const [traceCaptureMaxConversations, setTraceCaptureMaxConversations] = useState("10");
  const [traceCaptureMaxMessages, setTraceCaptureMaxMessages] = useState("200");
  const [traceCaptureHosts, setTraceCaptureHosts] = useState<string[]>([]);
  const [traceCaptureLog, setTraceCaptureLog] = useState<string[]>([]);

  useEffect(() => {
    void refreshMetadata();
  }, []);

  useEffect(() => {
    if (query.trim()) {
      void search(query);
    }
  }, [selectedServices, selectedBrowsers]);

  useEffect(() => {
    window.localStorage.setItem(retentionDaysStorageKey, retentionDays);
  }, [retentionDays]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const isTyping =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement ||
        target?.isContentEditable;

      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (event.key === "/" && !isTyping) {
        event.preventDefault();
        searchInputRef.current?.focus();
        return;
      }

      if (event.key === "Escape") {
        if (document.activeElement === searchInputRef.current && query.trim()) {
          setQuery("");
          setResults([]);
          setStatus("検索語を入力してください");
        } else {
          searchInputRef.current?.focus();
        }
      }
    }

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [query]);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    await search(query);
  }

  async function search(nextQuery: string) {
    const trimmed = nextQuery.trim();
    if (!trimmed) {
      setResults([]);
      setStatus("検索語を入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const nextResults = await invoke<SearchResult[]>("search_conversations", {
        query: trimmed,
        limit: 30,
        services: selectedServices,
        browsers: selectedBrowsers,
      });
      setResults(nextResults);
      setStatus(`${nextResults.length}件`);
    } catch (error) {
      recordError("検索", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function scan() {
    setIsBusy(true);
    try {
      const response = await invoke<ScanResponse>("scan_history", { limit: 2000 });
      setStatus(`${response.scanned}件をスキャンし、${response.stored}件を保存しました`);
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
    } catch (error) {
      recordError("再スキャン", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function deleteDatabase() {
    const confirmed = window.confirm(
      "ローカルDBを削除します。ブラウザ履歴は削除されません。続行しますか？",
    );
    if (!confirmed) {
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<DeleteDatabaseResponse>("delete_local_database");
      setResults([]);
      await refreshMetadata();
      setStatus(
        response.removed_files.length === 0
          ? "削除対象のDBはありませんでした"
          : `${response.removed_files.length}個のDBファイルを削除しました`,
      );
    } catch (error) {
      recordError("DB削除", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function optimizeDatabase() {
    setIsBusy(true);
    try {
      const response = await invoke<OptimizeDatabaseResponse>("optimize_local_database");
      await refreshMetadata();
      setStatus(
        `DBを最適化しました (${formatBytes(response.before_bytes)} -> ${formatBytes(
          response.after_bytes,
        )})`,
      );
    } catch (error) {
      recordError("DB最適化", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function applyRetention() {
    const days = Number(retentionDays);
    if (!Number.isFinite(days) || days < 1) {
      setStatus("保持期間は無制限です");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<RetentionCleanupResponse>("apply_retention", { days });
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
      setStatus(
        `${days}日より古いデータを削除しました（会話${formatNumber(
          response.conversations_deleted,
        )}件、訪問${formatNumber(response.visits_deleted)}件）`,
      );
    } catch (error) {
      recordError("保持期間適用", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function importOfficialExport() {
    const path = officialExportPath.trim();
    if (!path) {
      setStatus("公式エクスポートのzipまたはJSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<OfficialImportResponse>("import_official_export", { path });
      setOfficialExportPreview(null);
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
      setStatus(
        `公式エクスポートを取り込みました（ファイル${formatNumber(
          response.files_processed,
        )}件、会話${formatNumber(response.conversations_imported)}件、本文${formatNumber(
          response.messages_imported,
        )}件、新規${formatNumber(response.conversations_created)}件、更新${formatNumber(
          response.conversations_updated,
        )}件、置換本文${formatNumber(response.messages_replaced)}件）`,
      );
    } catch (error) {
      recordError("公式エクスポート取り込み", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function previewOfficialExport(pathOverride?: string) {
    const path = (pathOverride ?? officialExportPath).trim();
    if (!path) {
      setStatus("公式エクスポートのzipまたはJSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<OfficialImportPreviewResponse>("preview_official_export", {
        path,
      });
      setOfficialExportPreview(response);
      setStatus(
        `取り込み予定: ファイル${formatNumber(response.files_processed)}件、会話${formatNumber(
          response.conversations_imported,
        )}件、本文${formatNumber(response.messages_imported)}件`,
      );
    } catch (error) {
      setOfficialExportPreview(null);
      recordError("公式エクスポート確認", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function chooseOfficialExportFile() {
    setIsBusy(true);
    try {
      const selectedPath = await open({
        multiple: false,
        directory: false,
        filters: [
          {
            name: "Official export",
            extensions: ["zip", "json"],
          },
        ],
      });

      if (typeof selectedPath === "string") {
        setOfficialExportPath(selectedPath);
        setOfficialExportPreview(null);
        await previewOfficialExport(selectedPath);
      }
    } catch (error) {
      recordError("公式エクスポート選択", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function importBrowserTrace() {
    const path = browserTracePath.trim();
    if (!path) {
      setStatus("Browser Trace JSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<BrowserTraceImportResponse>("import_browser_trace", { path });
      setBrowserTracePreview(null);
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
      setStatus(
        `Browser Traceを取り込みました（会話${formatNumber(
          response.conversations_imported,
        )}件、本文${formatNumber(response.messages_imported)}件、新規${formatNumber(
          response.conversations_created,
        )}件、更新${formatNumber(response.conversations_updated)}件、置換本文${formatNumber(
          response.messages_replaced,
        )}件）`,
      );
    } catch (error) {
      recordError("Browser Trace取り込み", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function previewBrowserTrace(pathOverride?: string) {
    const path = (pathOverride ?? browserTracePath).trim();
    if (!path) {
      setStatus("Browser Trace JSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<BrowserTracePreviewResponse>("preview_browser_trace", {
        path,
      });
      setBrowserTracePreview(response);
      setStatus(
        `取り込み予定: 会話${formatNumber(
          response.conversations_imported,
        )}件、本文${formatNumber(response.messages_imported)}件`,
      );
    } catch (error) {
      setBrowserTracePreview(null);
      recordError("Browser Trace確認", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function chooseBrowserTraceFile() {
    setIsBusy(true);
    try {
      const selectedPath = await open({
        multiple: false,
        directory: false,
        filters: [
          {
            name: "Browser trace",
            extensions: ["json"],
          },
        ],
      });

      if (typeof selectedPath === "string") {
        setBrowserTracePath(selectedPath);
        setBrowserTracePreview(null);
        await previewBrowserTrace(selectedPath);
      }
    } catch (error) {
      recordError("Browser Trace選択", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function copyBrowserTraceCaptureScript() {
    const maxConversations = parsePositiveInteger(
      traceCaptureMaxConversations,
      "最大会話数",
    );
    const maxMessagesPerConversation = parsePositiveInteger(
      traceCaptureMaxMessages,
      "最大本文数",
    );
    if (maxConversations === null || maxMessagesPerConversation === null) {
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<BrowserTraceCaptureScriptResponse>(
        "build_browser_trace_capture_script",
        {
          service: traceCaptureService,
          accountLabel: traceCaptureAccountLabel,
          workspaceLabel: traceCaptureWorkspaceLabel,
          maxConversations,
          maxMessagesPerConversation,
        },
      );
      await writeClipboard(response.script);
      setTraceCaptureHosts(response.target_hosts);
      addTraceCaptureLog(
        `${serviceLabel[traceCaptureService]} / ${formatNumber(
          maxConversations,
        )}会話 / ${formatNumber(maxMessagesPerConversation)}本文`,
      );
      setStatus(
        `Browser Trace PoCスクリプトをコピーしました（対象: ${response.target_hosts.join(
          ", ",
        )}）`,
      );
    } catch (error) {
      recordError("Browser Traceスクリプト生成", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function deleteOfficialImportBodies() {
    const confirmed = window.confirm(
      "公式エクスポート由来の本文だけを削除します。会話タイトルとURLは残ります。続行しますか？",
    );
    if (!confirmed) {
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<DeleteOfficialImportBodiesResponse>(
        "delete_official_import_bodies",
      );
      setOfficialExportPreview(null);
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
      setStatus(
        `公式エクスポート本文を削除しました（本文${formatNumber(
          response.messages_deleted,
        )}件、会話${formatNumber(response.conversations_updated)}件を更新）`,
      );
    } catch (error) {
      recordError("公式エクスポート本文削除", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function refreshMetadata() {
    await Promise.all([loadFilterOptions(), loadIndexStatus()]);
  }

  async function loadFilterOptions() {
    try {
      const options = await invoke<FilterOptions>("list_filter_options");
      setBrowserOptions(options.browsers);
      setSelectedBrowsers((current) => {
        const next = current.filter((browser) => options.browsers.includes(browser));
        return next.length === current.length ? current : next;
      });
    } catch (error) {
      recordError("フィルタ更新", error);
    }
  }

  async function loadIndexStatus() {
    try {
      const nextStatus = await invoke<IndexStatus>("get_index_status");
      setIndexStatus(nextStatus);
    } catch (error) {
      recordError("インデックス状況", error);
    }
  }

  async function openResult(result: SearchResult) {
    setIsBusy(true);
    try {
      await invoke("open_conversation_url", { url: result.url });
      setStatus(`${serviceLabel[result.service]}を開きました`);
    } catch (error) {
      recordError("URLを開く", error);
    } finally {
      setIsBusy(false);
    }
  }

  function recordError(source: string, error: unknown) {
    const message = String(error);
    const occurredAt = new Date().toISOString();
    setStatus(message);
    setErrorLog((current) =>
      [
        {
          id: `${occurredAt}-${Math.random().toString(36).slice(2)}`,
          occurredAt,
          source,
          message,
        },
        ...current,
      ].slice(0, 10),
    );
  }

  function toggleService(service: Service) {
    setSelectedServices((current) => toggleValue(current, service));
  }

  function toggleBrowser(browser: string) {
    setSelectedBrowsers((current) => toggleValue(current, browser));
  }

  function parsePositiveInteger(value: string, label: string) {
    const parsed = Number(value);
    if (!Number.isInteger(parsed) || parsed < 1) {
      setStatus(`${label}は1以上の整数を入力してください`);
      return null;
    }

    return parsed;
  }

  function addTraceCaptureLog(message: string) {
    const occurredAt = new Date().toLocaleTimeString();
    setTraceCaptureLog((current) => [`${occurredAt} ${message}`, ...current].slice(0, 6));
  }

  return (
    <main className="app-shell">
      <section className="search-panel">
        <form className="search-row" onSubmit={onSubmit}>
          <input
            autoFocus
            ref={searchInputRef}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="ChatGPT / Claude / Gemini を横断検索"
          />
          <button type="submit" disabled={isBusy}>
            検索
          </button>
          <button type="button" disabled={isBusy} onClick={scan}>
            再スキャン
          </button>
        </form>
        <div className="filter-row">
          <div className="filter-group" aria-label="サービスフィルタ">
            {(Object.keys(serviceLabel) as Service[]).map((service) => (
              <button
                className={selectedServices.includes(service) ? "active" : ""}
                key={service}
                type="button"
                onClick={() => toggleService(service)}
              >
                {serviceLabel[service]}
              </button>
            ))}
          </div>
          <div className="filter-group" aria-label="ブラウザフィルタ">
            {browserOptions.map((browser) => (
              <button
                className={selectedBrowsers.includes(browser) ? "active" : ""}
                key={browser}
                type="button"
                onClick={() => toggleBrowser(browser)}
              >
                {browser}
              </button>
            ))}
          </div>
        </div>
        <div className="maintenance-row">
          <button type="button" disabled={isBusy} onClick={optimizeDatabase}>
            DB最適化
          </button>
          <label>
            保持期間
            <select
              value={retentionDays}
              onChange={(event) => setRetentionDays(event.target.value)}
              disabled={isBusy}
            >
              <option value="0">無制限</option>
              <option value="30">30日</option>
              <option value="90">90日</option>
              <option value="180">180日</option>
              <option value="365">365日</option>
            </select>
          </label>
          <button type="button" disabled={isBusy} onClick={applyRetention}>
            適用
          </button>
          <label className="export-path-control">
            公式エクスポート
            <input
              value={officialExportPath}
              onChange={(event) => {
                setOfficialExportPath(event.target.value);
                setOfficialExportPreview(null);
              }}
              disabled={isBusy}
              placeholder="~/Downloads/export.zip"
            />
          </label>
          <button type="button" disabled={isBusy} onClick={chooseOfficialExportFile}>
            選択
          </button>
          <button type="button" disabled={isBusy} onClick={() => previewOfficialExport()}>
            確認
          </button>
          <button type="button" disabled={isBusy} onClick={importOfficialExport}>
            取り込み
          </button>
          {officialExportPreview && (
            <span className="export-preview">
              {formatNumber(officialExportPreview.conversations_imported)}会話 /{" "}
              {formatNumber(officialExportPreview.messages_imported)}本文
            </span>
          )}
          <label className="export-path-control">
            Browser Trace
            <input
              value={browserTracePath}
              onChange={(event) => {
                setBrowserTracePath(event.target.value);
                setBrowserTracePreview(null);
              }}
              disabled={isBusy}
              placeholder="~/Downloads/browser-trace.json"
            />
          </label>
          <button type="button" disabled={isBusy} onClick={chooseBrowserTraceFile}>
            選択
          </button>
          <button type="button" disabled={isBusy} onClick={() => previewBrowserTrace()}>
            確認
          </button>
          <button type="button" disabled={isBusy} onClick={importBrowserTrace}>
            取り込み
          </button>
          {browserTracePreview && (
            <span className="export-preview">
              {formatNumber(browserTracePreview.conversations_imported)}会話 /{" "}
              {formatNumber(browserTracePreview.messages_imported)}本文
            </span>
          )}
          <button
            className="danger-button"
            type="button"
            disabled={isBusy}
            onClick={deleteOfficialImportBodies}
          >
            本文削除
          </button>
          <button className="danger-button" type="button" disabled={isBusy} onClick={deleteDatabase}>
            DB削除
          </button>
        </div>
        <div className="trace-capture-row" aria-label="Browser Trace Capture">
          <div className="trace-service-group" aria-label="Browser Trace対象サービス">
            {(Object.keys(serviceLabel) as Service[]).map((service) => (
              <button
                className={traceCaptureService === service ? "active" : ""}
                key={service}
                type="button"
                disabled={isBusy}
                onClick={() => {
                  setTraceCaptureService(service);
                  setTraceCaptureHosts([]);
                }}
              >
                {serviceLabel[service]}
              </button>
            ))}
          </div>
          <label>
            アカウント
            <input
              value={traceCaptureAccountLabel}
              onChange={(event) => setTraceCaptureAccountLabel(event.target.value)}
              disabled={isBusy}
              placeholder="Work"
            />
          </label>
          <label>
            Workspace
            <input
              value={traceCaptureWorkspaceLabel}
              onChange={(event) => setTraceCaptureWorkspaceLabel(event.target.value)}
              disabled={isBusy}
              placeholder={serviceLabel[traceCaptureService]}
            />
          </label>
          <label>
            最大会話
            <input
              inputMode="numeric"
              value={traceCaptureMaxConversations}
              onChange={(event) => setTraceCaptureMaxConversations(event.target.value)}
              disabled={isBusy}
            />
          </label>
          <label>
            最大本文
            <input
              inputMode="numeric"
              value={traceCaptureMaxMessages}
              onChange={(event) => setTraceCaptureMaxMessages(event.target.value)}
              disabled={isBusy}
            />
          </label>
          <button type="button" disabled={isBusy} onClick={copyBrowserTraceCaptureScript}>
            スクリプトコピー
          </button>
          {traceCaptureHosts.length > 0 && (
            <span className="trace-capture-hosts">対象 {traceCaptureHosts.join(" / ")}</span>
          )}
        </div>
        {traceCaptureLog.length > 0 && (
          <ol className="trace-capture-log">
            {traceCaptureLog.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ol>
        )}
        <div className="status-row">{isBusy ? "処理中..." : status}</div>
      </section>

      {indexStatus && (
        <section className="index-panel" aria-label="インデックス状況">
          <div className="metric-grid">
            <div className="metric-item">
              <span>会話</span>
              <strong>{formatNumber(indexStatus.conversation_count)}件</strong>
            </div>
            <div className="metric-item">
              <span>訪問</span>
              <strong>{formatNumber(indexStatus.visit_count)}件</strong>
            </div>
            <div className="metric-item">
              <span>本文あり</span>
              <strong>{formatNumber(indexStatus.body_count)}件</strong>
            </div>
            <div className="metric-item">
              <span>最終訪問</span>
              <strong>{formatDateOrDash(indexStatus.last_seen_at)}</strong>
            </div>
          </div>
          <div className="breakdown-grid">
            <div>
              <span>サービス</span>
              <div className="bucket-list">{renderBuckets(indexStatus.services)}</div>
            </div>
            <div>
              <span>ブラウザ</span>
              <div className="bucket-list">{renderBuckets(indexStatus.browsers)}</div>
            </div>
            <div>
              <span>プロファイル</span>
              <div className="bucket-list">{renderBuckets(indexStatus.profiles)}</div>
            </div>
            <div>
              <span>取得元</span>
              <div className="bucket-list">{renderBuckets(indexStatus.capture_sources)}</div>
            </div>
          </div>
          <div className="index-foot">
            <span>更新 {formatDateOrDash(indexStatus.updated_at)}</span>
            <span>{indexStatus.database_path}</span>
          </div>
        </section>
      )}

      <section className="error-panel" aria-label="エラーログ">
        <div className="error-head">
          <span>エラーログ</span>
          {errorLog.length > 0 && (
            <button type="button" onClick={() => setErrorLog([])}>
              クリア
            </button>
          )}
        </div>
        {errorLog.length === 0 ? (
          <div className="error-empty">エラーなし</div>
        ) : (
          <ol className="error-list">
            {errorLog.map((entry) => (
              <li key={entry.id}>
                <time>{formatDate(entry.occurredAt)}</time>
                <strong>{entry.source}</strong>
                <span>{entry.message}</span>
              </li>
            ))}
          </ol>
        )}
      </section>

      <section className="results" aria-live="polite">
        {results.map((result) => (
          <article className="result-item" key={result.id}>
            <div className="result-head">
              <div>
                <div className="result-service">{serviceLabel[result.service]}</div>
                <h2>{renderHighlightedText(result.title.trim() || "(no title)", query)}</h2>
              </div>
              <button type="button" disabled={isBusy} onClick={() => openResult(result)}>
                開く
              </button>
            </div>
            <p>{renderHighlightedText(result.url, query)}</p>
            <footer>
              {formatDate(result.last_seen_at)} / {result.browser} {result.profile} /{" "}
              {captureStatusLabel[result.capture_status] ??
                (result.has_body ? "本文あり" : "タイトルのみ")}
            </footer>
          </article>
        ))}
      </section>
    </main>
  );
}

function renderBuckets(buckets: IndexBucket[]) {
  if (buckets.length === 0) {
    return <span className="bucket-empty">-</span>;
  }

  return buckets.map((bucket) => (
    <span className="bucket" key={bucket.label}>
      {bucketLabel(bucket.label)} {formatNumber(bucket.count)}
    </span>
  ));
}

function bucketLabel(label: string) {
  return serviceLabel[label as Service] ?? sourceLabel[label] ?? label;
}

function renderHighlightedText(text: string, query: string) {
  const terms = searchHighlightTerms(query);
  if (terms.length === 0) {
    return text;
  }

  const pattern = new RegExp(`(${terms.map(escapeRegExp).join("|")})`, "gi");
  const lowerTerms = terms.map((term) => term.toLocaleLowerCase());

  return text.split(pattern).map((part, index) => {
    if (lowerTerms.includes(part.toLocaleLowerCase())) {
      return (
        <mark className="search-highlight" key={`${part}-${index}`}>
          {part}
        </mark>
      );
    }

    return part;
  });
}

function searchHighlightTerms(query: string) {
  return Array.from(
    new Set(
      query
        .split(/\s+/)
        .map((term) => term.trim())
        .filter(Boolean),
    ),
  ).sort((a, b) => b.length - a.length);
}

function escapeRegExp(value: string) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function toggleValue<T>(values: T[], value: T) {
  if (values.includes(value)) {
    return values.filter((current) => current !== value);
  }

  return [...values, value];
}

async function writeClipboard(value: string) {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(value);
    return;
  }

  const textarea = document.createElement("textarea");
  textarea.value = value;
  textarea.setAttribute("readonly", "true");
  textarea.style.position = "fixed";
  textarea.style.left = "-9999px";
  document.body.appendChild(textarea);
  textarea.select();
  const copied = document.execCommand("copy");
  textarea.remove();

  if (!copied) {
    throw new Error("クリップボードにコピーできませんでした");
  }
}

function formatNumber(value: number) {
  return new Intl.NumberFormat().format(value);
}

function formatBytes(value: number) {
  const kibibytes = new Intl.NumberFormat(undefined, {
    maximumFractionDigits: 1,
    minimumFractionDigits: 0,
  }).format(value / 1024);
  return `${kibibytes} KiB`;
}

function formatDateOrDash(value: string | null) {
  return value ? formatDate(value) : "-";
}

function formatDate(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }

  return date.toLocaleString();
}

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);

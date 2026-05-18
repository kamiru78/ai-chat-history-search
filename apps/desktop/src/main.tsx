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

type CaptureImportResponse = {
  database_path: string;
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type CaptureImportPreviewResponse = {
  conversations_imported: number;
  messages_imported: number;
  conversations_created: number;
  conversations_updated: number;
  messages_replaced: number;
};

type BrowserTraceImportResponse = CaptureImportResponse;
type BrowserTracePreviewResponse = CaptureImportPreviewResponse;
type WebSessionCaptureImportResponse = CaptureImportResponse;
type WebSessionCapturePreviewResponse = CaptureImportPreviewResponse;

type CaptureSourceRecord = {
  id: string;
  source_type: string;
  service: Service;
  account_label: string;
  workspace_label: string;
  permission_scope: string;
  last_captured_at: string | null;
  status: string;
  failed_conversation_count: number;
};

type NativeHostInstallResponse = {
  manifest_path: string;
  host_path: string;
  allowed_origin: string;
};

type NativeHostStatusResponse = {
  manifest_path: string;
  expected_host_path: string;
  expected_allowed_origin: string;
  manifest_exists: boolean;
  installed: boolean;
  host_path: string | null;
  allowed_origins: string[];
  issues: string[];
};

type BrowserTraceNetworkCandidate = {
  service: Service;
  method: string;
  url: string;
  host: string;
  path: string;
  endpoint_template: string;
  status: number | null;
  transport: string;
  api_family: string;
  resource_type: string | null;
  mime_type: string | null;
  request_id: string | null;
  auth_indicators: string[];
  pagination_indicators: string[];
  request_shape: string[];
  direct_call_risk: string;
  integration_policy: string;
  policy_reasons: string[];
  likelihood: string;
  evidence: string[];
};

type BrowserTraceNetworkBucket = {
  label: string;
  count: number;
};

type BrowserTraceNetworkServiceSummary = {
  service: Service;
  candidates: number;
  history_list_candidates: number;
  conversation_detail_candidates: number;
  stream_candidates: number;
  browser_session_only_candidates: number;
  investigate_before_use_candidates: number;
  do_not_call_directly_candidates: number;
};

type BrowserTraceNetworkEndpointObservation = {
  method: string;
  endpoint_template: string;
  transport: string;
  api_family: string;
  direct_call_risk: string;
  integration_policy: string;
  auth_indicators: string[];
  pagination_indicators: string[];
  request_shape: string[];
  status: number | null;
  mime_type: string | null;
};

type BrowserTraceNetworkServiceObservation = {
  service: Service;
  history_list: BrowserTraceNetworkEndpointObservation | null;
  conversation_detail: BrowserTraceNetworkEndpointObservation | null;
  generation_stream: BrowserTraceNetworkEndpointObservation | null;
  auth_indicators: string[];
  pagination_indicators: string[];
  notes: string[];
};

type BrowserTraceNetworkAnalysisResponse = {
  files_analyzed: number;
  requests_analyzed: number;
  service_summaries: BrowserTraceNetworkServiceSummary[];
  service_observations: BrowserTraceNetworkServiceObservation[];
  observation_markdown: string;
  policy_buckets: BrowserTraceNetworkBucket[];
  candidates: BrowserTraceNetworkCandidate[];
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
  web_session_capture: "Web Session Capture",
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
const chromeExtensionIdStorageKey = "ai-chat-history.chromeExtensionId";
const defaultChromeExtensionId = "bkhaamaobenpdacdahbpgeoogkdpeilc";
const webSessionScopeLabel: Record<string, string> = {
  current_conversation: "現在の会話",
  recent_conversations: "最近の会話",
};
const nativeHostIssueLabel: Record<string, string> = {
  manifest_not_found: "manifestなし",
  manifest_read_failed: "manifest読取不可",
  manifest_json_invalid: "manifest不正",
  name_mismatch: "host名不一致",
  type_mismatch: "stdio以外",
  host_path_mismatch: "host path要更新",
  allowed_origin_missing: "拡張ID未許可",
};

function formatNativeHostIssue(issue: string) {
  const key = issue.split(":", 1)[0];
  return nativeHostIssueLabel[key] ?? issue;
}

function nativeHostStatusFromInstall(response: NativeHostInstallResponse): NativeHostStatusResponse {
  return {
    manifest_path: response.manifest_path,
    expected_host_path: response.host_path,
    expected_allowed_origin: response.allowed_origin,
    manifest_exists: true,
    installed: true,
    host_path: response.host_path,
    allowed_origins: [response.allowed_origin],
    issues: [],
  };
}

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
  const [captureSources, setCaptureSources] = useState<CaptureSourceRecord[]>([]);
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
  const [webSessionCapturePath, setWebSessionCapturePath] = useState("");
  const [webSessionCapturePreview, setWebSessionCapturePreview] =
    useState<WebSessionCapturePreviewResponse | null>(null);
  const [networkTracePath, setNetworkTracePath] = useState("");
  const [networkTraceReport, setNetworkTraceReport] =
    useState<BrowserTraceNetworkAnalysisResponse | null>(null);
  const [chromeExtensionId, setChromeExtensionId] = useState(
    () => window.localStorage.getItem(chromeExtensionIdStorageKey) ?? defaultChromeExtensionId,
  );
  const [nativeHostStatus, setNativeHostStatus] = useState<NativeHostStatusResponse | null>(null);
  const [webSessionScope, setWebSessionScope] = useState("current_conversation");
  const [webSessionMaxCount, setWebSessionMaxCount] = useState("1");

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
    window.localStorage.setItem(chromeExtensionIdStorageKey, chromeExtensionId);
  }, [chromeExtensionId]);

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

  async function importWebSessionCapture() {
    const path = webSessionCapturePath.trim();
    if (!path) {
      setStatus("Web Session Capture JSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<WebSessionCaptureImportResponse>(
        "import_web_session_capture",
        { path },
      );
      setWebSessionCapturePreview(null);
      await refreshMetadata();
      if (query.trim()) {
        await search(query);
      }
      setStatus(
        `Web Session Captureを取り込みました（会話${formatNumber(
          response.conversations_imported,
        )}件、本文${formatNumber(response.messages_imported)}件、新規${formatNumber(
          response.conversations_created,
        )}件、更新${formatNumber(response.conversations_updated)}件、置換本文${formatNumber(
          response.messages_replaced,
        )}件）`,
      );
    } catch (error) {
      recordError("Web Session Capture取り込み", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function previewWebSessionCapture(pathOverride?: string) {
    const path = (pathOverride ?? webSessionCapturePath).trim();
    if (!path) {
      setStatus("Web Session Capture JSONファイルパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<WebSessionCapturePreviewResponse>(
        "preview_web_session_capture",
        { path },
      );
      setWebSessionCapturePreview(response);
      setStatus(
        `取り込み予定: 会話${formatNumber(
          response.conversations_imported,
        )}件、本文${formatNumber(response.messages_imported)}件`,
      );
    } catch (error) {
      setWebSessionCapturePreview(null);
      recordError("Web Session Capture確認", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function chooseWebSessionCaptureFile() {
    setIsBusy(true);
    try {
      const selectedPath = await open({
        multiple: false,
        directory: false,
        filters: [
          {
            name: "Web session capture",
            extensions: ["json"],
          },
        ],
      });

      if (typeof selectedPath === "string") {
        setWebSessionCapturePath(selectedPath);
        setWebSessionCapturePreview(null);
        await previewWebSessionCapture(selectedPath);
      }
    } catch (error) {
      recordError("Web Session Capture選択", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function installChromeNativeMessagingHost() {
    const extensionId = chromeExtensionId.trim();
    if (!extensionId) {
      setStatus("Chrome拡張IDを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<NativeHostInstallResponse>(
        "install_chrome_native_messaging_host",
        { extensionId },
      );
      setChromeExtensionId(extensionId);
      setNativeHostStatus(nativeHostStatusFromInstall(response));
      setStatus(`Native連携を登録しました: ${response.manifest_path}`);
    } catch (error) {
      recordError("Native連携登録", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function checkChromeNativeMessagingHost() {
    setIsBusy(true);
    try {
      await loadNativeHostStatus(undefined, false);
    } finally {
      setIsBusy(false);
    }
  }

  async function startChatGptUpdate() {
    const extensionId = chromeExtensionId.trim() || defaultChromeExtensionId;
    const maxCount = Number(webSessionMaxCount);
    if (!Number.isFinite(maxCount) || maxCount < 1) {
      setStatus("最大件数は1以上を指定してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<NativeHostInstallResponse>("install_chrome_native_messaging_host", {
        extensionId,
      });
      setChromeExtensionId(extensionId);
      setNativeHostStatus(nativeHostStatusFromInstall(response));
      await invoke("open_conversation_url", { url: "https://chatgpt.com/" });
      await loadCaptureSources();
      setStatus(
        `ChatGPTを開きました（対象: ${webSessionScopeLabel[webSessionScope]} / 最大${formatNumber(
          maxCount,
        )}件）`,
      );
    } catch (error) {
      recordError("ChatGPT更新", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function analyzeNetworkTrace(pathOverride?: string) {
    const path = (pathOverride ?? networkTracePath).trim();
    if (!path) {
      setStatus("browser-traceのrunディレクトリまたはNetwork JSONLパスを入力してください");
      return;
    }

    setIsBusy(true);
    try {
      const response = await invoke<BrowserTraceNetworkAnalysisResponse>(
        "analyze_browser_trace_network",
        { path },
      );
      setNetworkTraceReport(response);
      setStatus(
        `Network traceを解析しました（ファイル${formatNumber(
          response.files_analyzed,
        )}件、リクエスト${formatNumber(
          response.requests_analyzed,
        )}件、API候補${formatNumber(response.candidates.length)}件）`,
      );
    } catch (error) {
      setNetworkTraceReport(null);
      recordError("Browser Trace Network解析", error);
    } finally {
      setIsBusy(false);
    }
  }

  async function copyNetworkTraceMarkdown() {
    const markdown = networkTraceReport?.observation_markdown.trim();
    if (!markdown) {
      setStatus("コピーできる観測メモがありません");
      return;
    }

    try {
      await navigator.clipboard.writeText(markdown);
      setStatus("Network Traceの観測メモMarkdownをコピーしました");
    } catch (error) {
      recordError("Network Trace Markdownコピー", error);
    }
  }

  async function chooseNetworkTraceDirectory() {
    setIsBusy(true);
    try {
      const selectedPath = await open({
        multiple: false,
        directory: true,
      });

      if (typeof selectedPath === "string") {
        setNetworkTracePath(selectedPath);
        setNetworkTraceReport(null);
        await analyzeNetworkTrace(selectedPath);
      }
    } catch (error) {
      recordError("Browser Trace Network選択", error);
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
    await Promise.all([
      loadFilterOptions(),
      loadIndexStatus(),
      loadCaptureSources(),
      loadNativeHostStatus(),
    ]);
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

  async function loadCaptureSources() {
    try {
      const nextSources = await invoke<CaptureSourceRecord[]>("list_capture_sources");
      setCaptureSources(nextSources);
    } catch (error) {
      recordError("取得元状況", error);
    }
  }

  async function loadNativeHostStatus(extensionIdOverride?: string, quiet = true) {
    const extensionId =
      (extensionIdOverride ?? chromeExtensionId).trim() || defaultChromeExtensionId;
    try {
      const nextStatus = await invoke<NativeHostStatusResponse>(
        "get_chrome_native_messaging_host_status",
        { extensionId },
      );
      setChromeExtensionId(extensionId);
      setNativeHostStatus(nextStatus);
      if (!quiet) {
        const issueText = nextStatus.issues.map(formatNativeHostIssue).join(" / ");
        setStatus(
          nextStatus.installed
            ? `Native連携は登録済みです: ${nextStatus.manifest_path}`
            : `Native連携は要確認です: ${issueText || nextStatus.manifest_path}`,
        );
      }
      return nextStatus;
    } catch (error) {
      if (!quiet) {
        recordError("Native連携確認", error);
      }
      return null;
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

  const webSessionSource = captureSources.find(
    (source) => source.source_type === "web_session_capture" && source.service === "chatgpt",
  );
  const webSessionLastCapturedAt = webSessionSource?.last_captured_at ?? null;
  const webSessionFailedCount = webSessionSource?.failed_conversation_count ?? 0;
  const nativeHostStatusKind = nativeHostStatus?.installed
    ? "ready"
    : nativeHostStatus?.manifest_exists
      ? "stale"
      : nativeHostStatus
        ? "missing"
        : "unknown";
  const nativeHostStatusText =
    nativeHostStatusKind === "ready"
      ? "Native状態 登録済み"
      : nativeHostStatusKind === "stale"
        ? "Native状態 要再登録"
        : nativeHostStatusKind === "missing"
          ? "Native状態 未登録"
          : "Native状態 未確認";
  const nativeHostIssueText =
    nativeHostStatus && !nativeHostStatus.installed
      ? nativeHostStatus.issues.map(formatNativeHostIssue).join(" / ")
      : "";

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
          <label className="export-path-control">
            Web Session
            <input
              value={webSessionCapturePath}
              onChange={(event) => {
                setWebSessionCapturePath(event.target.value);
                setWebSessionCapturePreview(null);
              }}
              disabled={isBusy}
              placeholder="~/Downloads/web-session-capture.json"
            />
          </label>
          <button type="button" disabled={isBusy} onClick={chooseWebSessionCaptureFile}>
            選択
          </button>
          <button type="button" disabled={isBusy} onClick={() => previewWebSessionCapture()}>
            確認
          </button>
          <button type="button" disabled={isBusy} onClick={importWebSessionCapture}>
            取り込み
          </button>
          {webSessionCapturePreview && (
            <span className="export-preview">
              {formatNumber(webSessionCapturePreview.conversations_imported)}会話 /{" "}
              {formatNumber(webSessionCapturePreview.messages_imported)}本文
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
        <div className="web-session-row" aria-label="ChatGPT Web Session Capture">
          <button type="button" disabled={isBusy} onClick={startChatGptUpdate}>
            ChatGPTを更新
          </button>
          <label>
            対象範囲
            <select
              value={webSessionScope}
              onChange={(event) => setWebSessionScope(event.target.value)}
              disabled={isBusy}
            >
              <option value="current_conversation">現在の会話</option>
              <option value="recent_conversations" disabled>
                最近の会話
              </option>
            </select>
          </label>
          <label>
            最大件数
            <input
              type="number"
              min="1"
              max="1"
              value={webSessionMaxCount}
              onChange={(event) => setWebSessionMaxCount(event.target.value)}
              disabled={isBusy || webSessionScope === "current_conversation"}
            />
          </label>
          <button type="button" disabled>
            停止
          </button>
          <span className="web-session-metric">
            最終取得 {formatDateOrDash(webSessionLastCapturedAt)}
          </span>
          <span className="web-session-metric">
            失敗 {formatNumber(webSessionFailedCount)}件
          </span>
        </div>
        <div className="native-host-row" aria-label="Chrome Native Messaging連携">
          <label className="chrome-extension-id-control">
            Chrome拡張ID
            <input
              value={chromeExtensionId}
              onChange={(event) => {
                setChromeExtensionId(event.target.value.trim());
                setNativeHostStatus(null);
              }}
              disabled={isBusy}
              placeholder="abcdefghijklmnopabcdefghijklmnop"
            />
          </label>
          <button type="button" disabled={isBusy} onClick={installChromeNativeMessagingHost}>
            Native登録
          </button>
          <button type="button" disabled={isBusy} onClick={checkChromeNativeMessagingHost}>
            確認
          </button>
          <span
            className="native-host-status"
            data-state={nativeHostStatusKind}
            title={nativeHostStatus?.manifest_path ?? ""}
          >
            {nativeHostStatusText}
            {nativeHostIssueText ? `（${nativeHostIssueText}）` : ""}
          </span>
        </div>
        <div className="trace-network-row" aria-label="Browser Trace Network解析">
          <label className="network-trace-path-control">
            Network Trace
            <input
              value={networkTracePath}
              onChange={(event) => {
                setNetworkTracePath(event.target.value);
                setNetworkTraceReport(null);
              }}
              disabled={isBusy}
              placeholder="~/.o11y/run-id または requests.jsonl"
            />
          </label>
          <button type="button" disabled={isBusy} onClick={chooseNetworkTraceDirectory}>
            ディレクトリ
          </button>
          <button type="button" disabled={isBusy} onClick={() => analyzeNetworkTrace()}>
            解析
          </button>
          {networkTraceReport && (
            <span className="trace-network-summary">
              {formatNumber(networkTraceReport.candidates.length)}候補 /{" "}
              {formatNumber(networkTraceReport.requests_analyzed)}リクエスト
              {networkTraceReport.policy_buckets.length > 0
                ? ` / ${networkTraceReport.policy_buckets
                    .map((bucket) => `${networkPolicyLabel(bucket.label)} ${formatNumber(bucket.count)}`)
                    .join(" / ")}`
                : ""}
            </span>
          )}
        </div>
        {networkTraceReport && networkTraceReport.service_summaries.length > 0 && (
          <ol className="trace-service-summaries">
            {networkTraceReport.service_summaries.map((summary) => (
              <li key={summary.service}>
                <strong>{serviceLabel[summary.service]}</strong>
                <span>
                  候補 {formatNumber(summary.candidates)} / 履歴{" "}
                  {formatNumber(summary.history_list_candidates)} / 本文{" "}
                  {formatNumber(summary.conversation_detail_candidates)} / stream{" "}
                  {formatNumber(summary.stream_candidates)}
                </span>
                <small>
                  セッション限定 {formatNumber(summary.browser_session_only_candidates)} / 要調査{" "}
                  {formatNumber(summary.investigate_before_use_candidates)} / 直接利用しない{" "}
                  {formatNumber(summary.do_not_call_directly_candidates)}
                </small>
              </li>
            ))}
          </ol>
        )}
        {networkTraceReport && networkTraceReport.service_observations.length > 0 && (
          <ol className="trace-observations">
            {networkTraceReport.service_observations.map((observation) => (
              <li key={observation.service}>
                <strong>{serviceLabel[observation.service]}</strong>
                <div className="trace-observation-endpoints">
                  {renderObservedEndpoint("履歴一覧", observation.history_list)}
                  {renderObservedEndpoint("会話本文", observation.conversation_detail)}
                  {renderObservedEndpoint("生成stream", observation.generation_stream)}
                </div>
                <small>
                  認証 {formatObservationValues(observation.auth_indicators)} / ページング{" "}
                  {formatObservationValues(observation.pagination_indicators)}
                  {observation.notes.length > 0
                    ? ` / ${observation.notes.map(networkObservationNoteLabel).join(" / ")}`
                    : ""}
                </small>
              </li>
            ))}
          </ol>
        )}
        {networkTraceReport && networkTraceReport.observation_markdown.trim() && (
          <div className="trace-observation-markdown-panel">
            <div className="trace-observation-markdown-actions">
              <span>観測メモMarkdown</span>
              <button type="button" disabled={isBusy} onClick={copyNetworkTraceMarkdown}>
                コピー
              </button>
            </div>
            <pre className="trace-observation-markdown">{networkTraceReport.observation_markdown}</pre>
          </div>
        )}
        {networkTraceReport && networkTraceReport.candidates.length > 0 && (
          <ol className="trace-network-candidates">
            {networkTraceReport.candidates.slice(0, 8).map((candidate) => (
              <li key={`${candidate.method}-${candidate.url}`}>
                <strong>{serviceLabel[candidate.service]}</strong>
                <span>{candidate.method}</span>
                <code>{candidate.endpoint_template}</code>
                <small>
                  {networkLikelihoodLabel(candidate.likelihood)}
                  {" / "}
                  {networkPolicyLabel(candidate.integration_policy)}
                  {" / "}
                  {networkRiskLabel(candidate.direct_call_risk)}
                  {candidate.pagination_indicators.length > 0
                    ? ` / ${candidate.pagination_indicators.join(", ")}`
                    : ""}
                  {candidate.policy_reasons.length > 0
                    ? ` / 理由: ${candidate.policy_reasons.map(networkPolicyReasonLabel).join(", ")}`
                    : ""}
                  {candidate.status ? ` / ${candidate.status}` : ""}
                  {candidate.mime_type ? ` / ${candidate.mime_type}` : ""}
                </small>
              </li>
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

function networkLikelihoodLabel(value: string) {
  const labels: Record<string, string> = {
    history_list: "履歴一覧候補",
    conversation_detail: "会話本文候補",
    stream: "生成ストリーム候補",
    side_effect: "副作用endpoint",
    other_api: "API候補",
  };

  return labels[value] ?? value;
}

function networkRiskLabel(value: string) {
  const labels: Record<string, string> = {
    session_bound_auth: "セッション認証あり",
    session_bound_stream: "セッション認証ストリーム",
    unknown_no_auth_seen: "認証未検出",
  };

  return labels[value] ?? value;
}

function networkPolicyLabel(value: string) {
  const labels: Record<string, string> = {
    browser_session_only: "ブラウザセッション内限定",
    investigate_before_use: "要調査",
    do_not_call_directly: "直接利用しない",
  };

  return labels[value] ?? value;
}

function networkPolicyReasonLabel(value: string) {
  const labels: Record<string, string> = {
    auth_not_observed_in_trace: "認証未観測",
    generation_or_streaming_endpoint: "生成/stream系",
    requires_user_web_session: "ユーザーWebセッション必須",
    session_bound_auth: "セッション認証依存",
    session_bound_stream: "セッション認証stream",
    side_effect_endpoint: "副作用endpoint",
    streaming_endpoint: "stream endpoint",
    web_ui_internal_path: "Web UI内部API",
  };

  return labels[value] ?? value;
}

function renderObservedEndpoint(
  label: string,
  endpoint: BrowserTraceNetworkEndpointObservation | null,
) {
  if (!endpoint) {
    return (
      <div className="trace-observation-endpoint">
        <span>{label}</span>
        <em>未観測</em>
      </div>
    );
  }

  return (
    <div className="trace-observation-endpoint">
      <span>{label}</span>
      <code>{endpoint.endpoint_template}</code>
      <small>
        {endpoint.method} / {networkPolicyLabel(endpoint.integration_policy)} /{" "}
        {networkRiskLabel(endpoint.direct_call_risk)}
        {endpoint.pagination_indicators.length > 0
          ? ` / ${endpoint.pagination_indicators.join(", ")}`
          : ""}
      </small>
    </div>
  );
}

function formatObservationValues(values: string[]) {
  return values.length > 0 ? values.join(", ") : "未観測";
}

function networkObservationNoteLabel(value: string) {
  const labels: Record<string, string> = {
    history_list_not_observed: "履歴一覧未観測",
    conversation_detail_not_observed: "本文未観測",
    generation_or_streaming_endpoint_present: "生成系あり",
    side_effect_endpoint_present: "副作用endpointあり",
    auth_not_observed: "認証未観測",
  };

  return labels[value] ?? value;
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

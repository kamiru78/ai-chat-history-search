import React, { FormEvent, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import "./styles.css";

type Service = "chatgpt" | "claude" | "gemini";

type SearchResult = {
  id: string;
  service: Service;
  title: string;
  url: string;
  browser: string;
  profile: string;
  last_seen_at: string;
  has_body: boolean;
};

type ScanResponse = {
  scanned: number;
  stored: number;
  database_path: string;
};

const serviceLabel: Record<Service, string> = {
  chatgpt: "ChatGPT",
  claude: "Claude",
  gemini: "Gemini",
};

function App() {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<SearchResult[]>([]);
  const [status, setStatus] = useState("検索語を入力してください");
  const [isBusy, setIsBusy] = useState(false);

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
      });
      setResults(nextResults);
      setStatus(`${nextResults.length}件`);
    } catch (error) {
      setStatus(String(error));
    } finally {
      setIsBusy(false);
    }
  }

  async function scan() {
    setIsBusy(true);
    try {
      const response = await invoke<ScanResponse>("scan_history", { limit: 2000 });
      setStatus(`${response.scanned}件をスキャンし、${response.stored}件を保存しました`);
      if (query.trim()) {
        await search(query);
      }
    } catch (error) {
      setStatus(String(error));
    } finally {
      setIsBusy(false);
    }
  }

  async function openResult(result: SearchResult) {
    setIsBusy(true);
    try {
      await invoke("open_conversation_url", { url: result.url });
      setStatus(`${serviceLabel[result.service]}を開きました`);
    } catch (error) {
      setStatus(String(error));
    } finally {
      setIsBusy(false);
    }
  }

  return (
    <main className="app-shell">
      <section className="search-panel">
        <form className="search-row" onSubmit={onSubmit}>
          <input
            autoFocus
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
        <div className="status-row">{isBusy ? "処理中..." : status}</div>
      </section>

      <section className="results" aria-live="polite">
        {results.map((result) => (
          <article className="result-item" key={result.id}>
            <div className="result-head">
              <div>
                <div className="result-service">{serviceLabel[result.service]}</div>
                <h2>{result.title.trim() || "(no title)"}</h2>
              </div>
              <button type="button" disabled={isBusy} onClick={() => openResult(result)}>
                開く
              </button>
            </div>
            <p>{result.url}</p>
            <footer>
              {formatDate(result.last_seen_at)} / {result.browser} {result.profile} /{" "}
              {result.has_body ? "本文あり" : "タイトルのみ"}
            </footer>
          </article>
        ))}
      </section>
    </main>
  );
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

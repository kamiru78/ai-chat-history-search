(() => {
  const config = __AI_CHAT_HISTORY_TRACE_CONFIG__;
  const targetHosts = {
    chatgpt: ["chatgpt.com", "chat.openai.com"],
    claude: ["claude.ai"],
    gemini: ["gemini.google.com"],
  };
  const allowedHosts = targetHosts[config.service] || [];

  if (!allowedHosts.includes(window.location.hostname)) {
    window.alert(
      `AI Chat History Trace can run on ${allowedHosts.join(", ")} only.`,
    );
    return;
  }

  if (window.__aiChatHistoryTrace?.stop) {
    window.__aiChatHistoryTrace.stop(false);
  }

  const state = {
    conversations: new Map(),
    logs: [],
    stopped: false,
    lastUrl: "",
  };
  const overlay = createOverlay();
  const originalPushState = window.history.pushState;
  const originalReplaceState = window.history.replaceState;
  let scanTimer = 0;
  let interval = 0;

  function addLog(message) {
    const line = `${new Date().toLocaleTimeString()} ${message}`;
    state.logs = [line, ...state.logs].slice(0, 8);
    renderOverlay();
  }

  function createOverlay() {
    const root = document.createElement("div");
    root.dataset.aiChatHistoryTraceOverlay = "true";
    Object.assign(root.style, {
      position: "fixed",
      right: "16px",
      bottom: "16px",
      zIndex: "2147483647",
      width: "320px",
      maxWidth: "calc(100vw - 32px)",
      border: "1px solid #9aa3af",
      borderRadius: "8px",
      padding: "10px",
      background: "#ffffff",
      color: "#202124",
      boxShadow: "0 10px 28px rgba(32, 33, 36, 0.22)",
      font: "12px/1.4 system-ui, -apple-system, BlinkMacSystemFont, Segoe UI, sans-serif",
    });
    document.documentElement.appendChild(root);
    return root;
  }

  function renderOverlay() {
    const conversations = state.conversations.size;
    const messages = Array.from(state.conversations.values()).reduce(
      (sum, conversation) => sum + conversation.messages.length,
      0,
    );
    const stopped = state.stopped ? "Stopped" : "Running";
    const logs = state.logs
      .map((line) => `<li style="overflow-wrap:anywhere">${escapeHtml(line)}</li>`)
      .join("");

    overlay.innerHTML = `
      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px">
        <strong>AI Chat History Trace</strong>
        <span>${escapeHtml(stopped)}</span>
      </div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:6px;margin-bottom:8px">
        <span>Service: ${escapeHtml(config.service)}</span>
        <span>Conversations: ${conversations}/${config.maxConversations}</span>
        <span>Messages: ${messages}</span>
        <span>Limit: ${config.maxMessagesPerConversation}</span>
      </div>
      <div style="display:flex;gap:6px;margin-bottom:8px">
        <button data-action="download" style="${buttonStyle()}">Download</button>
        <button data-action="stop" style="${buttonStyle()}">Stop</button>
      </div>
      <ol style="display:grid;gap:4px;max-height:130px;overflow:auto;margin:0;padding-left:18px">${logs}</ol>
    `;
    overlay.querySelector('[data-action="download"]')?.addEventListener("click", () => {
      downloadTrace();
    });
    overlay.querySelector('[data-action="stop"]')?.addEventListener("click", () => {
      stop(true);
    });
  }

  function buttonStyle() {
    return [
      "height:28px",
      "border:1px solid #9aa3af",
      "border-radius:6px",
      "padding:0 10px",
      "background:#ffffff",
      "color:#1f2937",
      "font:inherit",
      "cursor:pointer",
    ].join(";");
  }

  function escapeHtml(value) {
    return String(value).replace(/[&<>"']/g, (character) => {
      const replacements = {
        "&": "&amp;",
        "<": "&lt;",
        ">": "&gt;",
        '"': "&quot;",
        "'": "&#39;",
      };
      return replacements[character];
    });
  }

  function scheduleScan() {
    if (state.stopped) {
      return;
    }
    window.clearTimeout(scanTimer);
    scanTimer = window.setTimeout(scan, 250);
  }

  function scan() {
    if (state.stopped) {
      return;
    }

    const url = normalizeUrl(window.location.href);
    const canonicalUrl = canonicalConversationUrl(url);
    const key = canonicalUrl || url;
    if (!state.conversations.has(key) && state.conversations.size >= config.maxConversations) {
      if (state.lastUrl !== key) {
        addLog("Conversation limit reached");
        state.lastUrl = key;
      }
      return;
    }

    const messages = extractMessages().slice(0, config.maxMessagesPerConversation);
    const conversation = {
      service: config.service,
      conversation_id: conversationIdFromUrl(url),
      title: cleanTitle(document.title),
      url: window.location.href,
      canonical_url: canonicalUrl || url,
      captured_at: new Date().toISOString(),
      capture_status: messages.length > 0 ? "partial" : "title_only",
      account_label: config.accountLabel,
      workspace_label: config.workspaceLabel,
      messages,
    };
    state.conversations.set(key, conversation);

    const changedPage = state.lastUrl !== key;
    state.lastUrl = key;
    addLog(
      `${changedPage ? "Captured" : "Updated"} ${messages.length} messages from ${conversation.title || key}`,
    );
  }

  function extractMessages() {
    const elements = messageElements();
    const messages = [];
    const seen = new Set();

    for (const element of elements) {
      if (element.closest("[data-ai-chat-history-trace-overlay]")) {
        continue;
      }

      const text = cleanText(element.innerText || element.textContent || "");
      if (!text || text.length < 2) {
        continue;
      }

      const fingerprint = `${roleForElement(element)}:${text}`;
      if (seen.has(fingerprint)) {
        continue;
      }
      seen.add(fingerprint);
      messages.push({
        role: roleForElement(element),
        index: messages.length,
        text,
      });
    }

    return messages;
  }

  function messageElements() {
    const selectors = selectorsForService(config.service);
    const candidates = Array.from(document.querySelectorAll(selectors.join(",")));
    const filtered = candidates.filter((element) => {
      const text = cleanText(element.innerText || element.textContent || "");
      if (!text || text.length < 2) {
        return false;
      }
      return !candidates.some((other) => {
        if (other === element || !element.contains(other)) {
          return false;
        }
        const otherText = cleanText(other.innerText || other.textContent || "");
        return otherText.length >= 2;
      });
    });

    return filtered.length > 0 ? filtered : genericMessageElements();
  }

  function selectorsForService(service) {
    if (service === "chatgpt") {
      return ["[data-message-author-role]", "main article"];
    }
    if (service === "claude") {
      return [
        '[data-testid="user-message"]',
        '[data-testid*="message"]',
        "[data-is-streaming]",
        "main article",
      ];
    }
    if (service === "gemini") {
      return [
        "user-query",
        "model-response",
        "[data-response-index]",
        '[data-test-id*="response"]',
        "main article",
      ];
    }
    return ["main article"];
  }

  function genericMessageElements() {
    return Array.from(
      document.querySelectorAll(
        'main article, main [role="article"], main [data-testid*="message"]',
      ),
    );
  }

  function roleForElement(element) {
    const explicit = element.getAttribute("data-message-author-role");
    if (explicit) {
      return normalizeRole(explicit);
    }

    const attributes = Array.from(element.attributes)
      .map((attribute) => `${attribute.name}=${attribute.value}`)
      .join(" ")
      .toLowerCase();
    if (/(user|human|prompt|query)/.test(attributes)) {
      return "user";
    }
    if (/(assistant|bot|model|response|answer|completion)/.test(attributes)) {
      return "assistant";
    }
    return "unknown";
  }

  function normalizeRole(value) {
    const role = String(value).trim().toLowerCase();
    if (role === "user" || role === "human") {
      return "user";
    }
    if (role === "assistant" || role === "model" || role === "bot") {
      return "assistant";
    }
    if (role === "system") {
      return "system";
    }
    return "unknown";
  }

  function cleanText(value) {
    return String(value).replace(/\s+/g, " ").trim();
  }

  function cleanTitle(value) {
    return cleanText(value)
      .replace(/\s*[|-]\s*ChatGPT\s*$/i, "")
      .replace(/\s*[|-]\s*Claude\s*$/i, "")
      .replace(/\s*[|-]\s*Gemini\s*$/i, "");
  }

  function normalizeUrl(value) {
    const url = new URL(value);
    url.hash = "";
    url.search = "";
    return url.toString().replace(/\/$/, "");
  }

  function conversationIdFromUrl(value) {
    const patterns = {
      chatgpt: /\/c\/([^/?#]+)/,
      claude: /\/chat\/([^/?#]+)/,
      gemini: /\/app\/([^/?#]+)/,
    };
    return patterns[config.service]?.exec(value)?.[1] || null;
  }

  function canonicalConversationUrl(value) {
    const conversationId = conversationIdFromUrl(value);
    if (!conversationId) {
      return normalizeUrl(value);
    }
    if (config.service === "chatgpt") {
      return `https://chatgpt.com/c/${conversationId}`;
    }
    if (config.service === "claude") {
      return `https://claude.ai/chat/${conversationId}`;
    }
    if (config.service === "gemini") {
      return `https://gemini.google.com/app/${conversationId}`;
    }
    return normalizeUrl(value);
  }

  function downloadTrace() {
    const payload = {
      version: 1,
      generated_at: new Date().toISOString(),
      conversations: Array.from(state.conversations.values()),
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], {
      type: "application/json",
    });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = `ai-chat-history-browser-trace-${config.service}-${new Date()
      .toISOString()
      .replace(/[:.]/g, "-")}.json`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    addLog("Downloaded trace JSON");
  }

  function stop(shouldDownload) {
    if (state.stopped) {
      return;
    }
    state.stopped = true;
    window.clearTimeout(scanTimer);
    window.clearInterval(interval);
    observer.disconnect();
    window.removeEventListener("popstate", scheduleScan);
    window.history.pushState = originalPushState;
    window.history.replaceState = originalReplaceState;
    if (shouldDownload) {
      downloadTrace();
    } else {
      overlay.remove();
      return;
    }
    renderOverlay();
  }

  const observer = new MutationObserver(scheduleScan);
  observer.observe(document.documentElement, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  window.history.pushState = function pushState(...args) {
    const result = originalPushState.apply(this, args);
    scheduleScan();
    return result;
  };
  window.history.replaceState = function replaceState(...args) {
    const result = originalReplaceState.apply(this, args);
    scheduleScan();
    return result;
  };
  window.addEventListener("popstate", scheduleScan);
  interval = window.setInterval(scheduleScan, 2000);
  window.__aiChatHistoryTrace = { stop };

  addLog("Started visible-page trace");
  scheduleScan();
})();

(function attachAiChatHistoryCapture(global) {
  "use strict";

  const CAPTURE_MESSAGE_TYPE = "ai-chat-history.capture-current-chatgpt-conversation";
  const DOWNLOAD_MESSAGE_TYPE = "ai-chat-history.download-web-session-capture";
  const DELIVERY_STATUS_MESSAGE_TYPE = "ai-chat-history.delivery-status";
  const CAPTURE_STATUS_COMPLETE = "complete";
  const CAPTURE_STATUS_TITLE_ONLY = "title_only";
  const DEFAULT_TITLE = "Untitled ChatGPT conversation";

  function conversationIdFromUrl(url) {
    try {
      const parsed = new URL(url);
      const match = parsed.pathname.match(/\/c\/([^/?#]+)/);
      return match ? decodeURIComponent(match[1]) : null;
    } catch (_error) {
      return null;
    }
  }

  function normalizeTitle(title) {
    const trimmed = String(title || "").trim();
    if (!trimmed) {
      return DEFAULT_TITLE;
    }
    return trimmed.replace(/\s*[|-]\s*ChatGPT\s*$/i, "").trim() || DEFAULT_TITLE;
  }

  function canonicalChatGptUrl(conversationId) {
    return `https://chatgpt.com/c/${conversationId}`;
  }

  function safeFileSegment(value) {
    return String(value || "conversation")
      .trim()
      .replace(/[^a-z0-9._-]+/gi, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 80) || "conversation";
  }

  function textFromElement(element) {
    return String(element?.innerText || element?.textContent || "")
      .replace(/\n{3,}/g, "\n\n")
      .trim();
  }

  function roleFromElement(element) {
    const explicitRole =
      element?.getAttribute?.("data-message-author-role") ||
      element?.querySelector?.("[data-message-author-role]")?.getAttribute(
        "data-message-author-role",
      );
    if (explicitRole === "user" || explicitRole === "assistant" || explicitRole === "system") {
      return explicitRole;
    }

    const label = String(element?.getAttribute?.("aria-label") || "").toLowerCase();
    if (label.includes("you") || label.includes("user")) {
      return "user";
    }
    if (label.includes("chatgpt") || label.includes("assistant")) {
      return "assistant";
    }
    return "unknown";
  }

  function messageTextFromTurn(turn) {
    const roleElement = turn.matches?.("[data-message-author-role]")
      ? turn
      : turn.querySelector?.("[data-message-author-role]");
    const markdown =
      roleElement?.querySelector?.(".markdown, [data-message-content], .whitespace-pre-wrap") ||
      turn.querySelector?.(".markdown, [data-message-content], .whitespace-pre-wrap") ||
      roleElement ||
      turn;
    return textFromElement(markdown);
  }

  function collectMessagesFromDocument(document) {
    const turns = Array.from(
      document.querySelectorAll(
        '[data-testid^="conversation-turn-"], article, [data-message-author-role]',
      ),
    );
    const seen = new Set();
    const messages = [];

    for (const turn of turns) {
      const role = roleFromElement(turn);
      const text = messageTextFromTurn(turn);
      const key = `${role}\n${text}`;
      if (!text || seen.has(key)) {
        continue;
      }
      seen.add(key);
      messages.push({
        role,
        index: messages.length,
        text,
      });
    }

    return messages;
  }

  function buildCapturePayload({ conversationId, title, url, capturedAt, messages }) {
    const canonicalUrl = canonicalChatGptUrl(conversationId);
    const cleanMessages = Array.isArray(messages)
      ? messages
          .map((message, index) => ({
            role: message.role || "unknown",
            index,
            text: String(message.text || "").trim(),
          }))
          .filter((message) => message.text)
      : [];

    return {
      conversations: [
        {
          source_type: "web_session_capture",
          service: "chatgpt",
          conversation_id: conversationId,
          title: normalizeTitle(title),
          url: url || canonicalUrl,
          canonical_url: canonicalUrl,
          captured_at: capturedAt || new Date().toISOString(),
          capture_status: cleanMessages.length > 0 ? CAPTURE_STATUS_COMPLETE : CAPTURE_STATUS_TITLE_ONLY,
          account_label: "ChatGPT Web session",
          workspace_label: "ChatGPT",
          permission_scope: "user_initiated_web_session_capture",
          messages: cleanMessages,
        },
      ],
    };
  }

  function downloadJson(payload, conversationId) {
    const blob = new Blob([`${JSON.stringify(payload, null, 2)}\n`], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `web-session-capture-${safeFileSegment(conversationId)}.json`;
    anchor.rel = "noopener";
    document.documentElement.append(anchor);
    anchor.click();
    anchor.remove();
    URL.revokeObjectURL(url);
  }

  function showToast(message) {
    const toast = document.createElement("div");
    toast.textContent = message;
    toast.style.cssText = [
      "position:fixed",
      "right:16px",
      "bottom:16px",
      "z-index:2147483647",
      "padding:10px 12px",
      "border:1px solid #c9ced6",
      "border-radius:6px",
      "background:#ffffff",
      "color:#1f2937",
      "font:13px system-ui,-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif",
      "box-shadow:0 10px 24px rgba(15,23,42,.18)",
    ].join(";");
    document.documentElement.append(toast);
    setTimeout(() => toast.remove(), 3000);
  }

  function captureCurrentChatGptConversation(document, location, capturedAt) {
    const conversationId = conversationIdFromUrl(location.href);
    if (!conversationId) {
      throw new Error("Open a ChatGPT conversation URL before capturing.");
    }

    return buildCapturePayload({
      conversationId,
      title: document.title,
      url: location.href,
      capturedAt,
      messages: collectMessagesFromDocument(document),
    });
  }

  function downloadPayload(payload) {
    const conversation = payload?.conversations?.[0];
    if (!conversation?.conversation_id) {
      throw new Error("Web Session Capture payload is missing conversation_id.");
    }

    downloadJson(payload, conversation.conversation_id);
    showToast(
      `Captured ${conversation.messages?.length || 0} messages for AI Chat History Search.`,
    );
  }

  function captureCurrentPayload() {
    return captureCurrentChatGptConversation(document, location);
  }

  function captureResponse() {
    try {
      return { ok: true, payload: captureCurrentPayload() };
    } catch (error) {
      showToast(error instanceof Error ? error.message : String(error));
      return {
        ok: false,
        error: error instanceof Error ? error.message : String(error),
      };
    }
  }

  if (typeof chrome !== "undefined" && chrome.runtime?.onMessage) {
    chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
      if (message?.type === CAPTURE_MESSAGE_TYPE) {
        sendResponse(captureResponse());
        return false;
      }
      if (message?.type === DOWNLOAD_MESSAGE_TYPE) {
        try {
          downloadPayload(message.payload);
          sendResponse({ ok: true });
        } catch (error) {
          showToast(error instanceof Error ? error.message : String(error));
          sendResponse({
            ok: false,
            error: error instanceof Error ? error.message : String(error),
          });
        }
        return false;
      }
      if (message?.type === DELIVERY_STATUS_MESSAGE_TYPE) {
        showToast(message.message || "Captured for AI Chat History Search.");
        sendResponse({ ok: true });
        return false;
      }
      return false;
    });
  }

  const api = {
    CAPTURE_MESSAGE_TYPE,
    DELIVERY_STATUS_MESSAGE_TYPE,
    DOWNLOAD_MESSAGE_TYPE,
    buildCapturePayload,
    captureCurrentChatGptConversation,
    collectMessagesFromDocument,
    conversationIdFromUrl,
    downloadPayload,
    normalizeTitle,
    safeFileSegment,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  } else {
    global.aiChatHistoryCapture = api;
  }
})(globalThis);

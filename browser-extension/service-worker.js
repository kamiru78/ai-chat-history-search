(function attachAiChatHistoryServiceWorker(global) {
  "use strict";

  const CAPTURE_MESSAGE_TYPE = "ai-chat-history.capture-current-chatgpt-conversation";
  const DOWNLOAD_MESSAGE_TYPE = "ai-chat-history.download-web-session-capture";
  const DELIVERY_STATUS_MESSAGE_TYPE = "ai-chat-history.delivery-status";
  const NATIVE_HOST_NAME = "ai_chat_history_search";

  function isChatGptTab(tab) {
    return (
      typeof tab?.url === "string" &&
      (tab.url.startsWith("https://chatgpt.com/") ||
        tab.url.startsWith("https://chat.openai.com/"))
    );
  }

  function capturePayloadFromResponse(response) {
    if (!response?.ok) {
      throw new Error(response?.error || "Failed to capture the current ChatGPT conversation.");
    }
    if (!response.payload) {
      throw new Error("Capture response did not include a payload.");
    }
    return response.payload;
  }

  async function captureOrInject(tabId, transport) {
    try {
      return await transport.sendCaptureMessage(tabId);
    } catch (_error) {
      await transport.injectContentScript(tabId);
      return transport.sendCaptureMessage(tabId);
    }
  }

  async function captureAndDeliver(tab, transport = defaultTransport()) {
    if (!tab?.id || !isChatGptTab(tab)) {
      return { delivered: "skipped" };
    }

    const response = await captureOrInject(tab.id, transport);
    const payload = capturePayloadFromResponse(response);

    try {
      const nativeResponse = await transport.sendNativePayload(payload);
      await transport.sendDeliveryStatusMessage(
        tab.id,
        nativeSuccessMessage(nativeResponse),
      );
      return { delivered: "native" };
    } catch (error) {
      await transport.sendDownloadMessage(tab.id, payload);
      return {
        delivered: "download",
        fallback_reason: error instanceof Error ? error.message : String(error),
      };
    }
  }

  function defaultTransport() {
    return {
      sendCaptureMessage(tabId) {
        return chrome.tabs.sendMessage(tabId, { type: CAPTURE_MESSAGE_TYPE });
      },
      injectContentScript(tabId) {
        return chrome.scripting.executeScript({
          target: { tabId },
          files: ["content-script.js"],
        });
      },
      sendDownloadMessage(tabId, payload) {
        return chrome.tabs.sendMessage(tabId, {
          type: DOWNLOAD_MESSAGE_TYPE,
          payload,
        });
      },
      sendDeliveryStatusMessage(tabId, message) {
        return chrome.tabs.sendMessage(tabId, {
          type: DELIVERY_STATUS_MESSAGE_TYPE,
          message,
        });
      },
      sendNativePayload(payload) {
        return sendNativePayload(payload);
      },
    };
  }

  function nativeSuccessMessage(response) {
    const summary = response?.summary;
    if (!summary) {
      return "Captured for AI Chat History Search.";
    }

    return `Imported ${summary.conversations_imported || 0} conversations and ${
      summary.messages_imported || 0
    } messages into AI Chat History Search.`;
  }

  function sendNativePayload(payload) {
    return new Promise((resolve, reject) => {
      if (!chrome.runtime?.connectNative) {
        reject(new Error("Native Messaging is not available."));
        return;
      }

      const port = chrome.runtime.connectNative(NATIVE_HOST_NAME);
      let settled = false;
      const settle = (callback, value) => {
        if (settled) {
          return;
        }
        settled = true;
        callback(value);
      };

      port.onMessage.addListener((message) => {
        if (message?.ok) {
          settle(resolve, message);
        } else {
          settle(reject, new Error(message?.error || "Native host rejected the capture payload."));
        }
        port.disconnect();
      });
      port.onDisconnect.addListener(() => {
        const message =
          chrome.runtime.lastError?.message || "Native host disconnected before acknowledging.";
        settle(reject, new Error(message));
      });
      port.postMessage({
        type: "import_web_session_capture",
        payload,
      });
    });
  }

  if (typeof chrome !== "undefined" && chrome.action?.onClicked) {
    chrome.action.onClicked.addListener((tab) => {
      captureAndDeliver(tab).catch((_error) => {
        // The content script already reports capture/download failures to the page.
      });
    });
  }

  const api = {
    CAPTURE_MESSAGE_TYPE,
    DELIVERY_STATUS_MESSAGE_TYPE,
    DOWNLOAD_MESSAGE_TYPE,
    NATIVE_HOST_NAME,
    captureAndDeliver,
    capturePayloadFromResponse,
    isChatGptTab,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  } else {
    global.aiChatHistoryServiceWorker = api;
  }
})(globalThis);

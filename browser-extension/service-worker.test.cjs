const test = require("node:test");
const assert = require("node:assert/strict");

const {
  DELIVERY_STATUS_MESSAGE_TYPE,
  DOWNLOAD_MESSAGE_TYPE,
  NATIVE_HOST_NAME,
  captureAndDeliver,
  capturePayloadFromResponse,
  isChatGptTab,
} = require("./service-worker.js");

test("isChatGptTab only accepts ChatGPT tabs", () => {
  assert.equal(isChatGptTab({ url: "https://chatgpt.com/c/abc-123" }), true);
  assert.equal(isChatGptTab({ url: "https://chat.openai.com/c/legacy-id" }), true);
  assert.equal(isChatGptTab({ url: "https://example.com/c/abc-123" }), false);
  assert.equal(isChatGptTab({}), false);
});

test("capturePayloadFromResponse rejects failed captures", () => {
  assert.throws(
    () => capturePayloadFromResponse({ ok: false, error: "not a conversation" }),
    /not a conversation/,
  );
  assert.throws(() => capturePayloadFromResponse({ ok: true }), /payload/);
});

test("captureAndDeliver sends payload to native host when available", async () => {
  const payload = { conversations: [{ conversation_id: "abc-123" }] };
  const calls = [];

  const result = await captureAndDeliver(
    { id: 7, url: "https://chatgpt.com/c/abc-123" },
    {
      sendCaptureMessage: async (tabId) => {
        calls.push(["capture", tabId]);
        return { ok: true, payload };
      },
      injectContentScript: async (tabId) => calls.push(["inject", tabId]),
      sendNativePayload: async (capturedPayload) => {
        calls.push(["native", NATIVE_HOST_NAME, capturedPayload]);
        return { ok: true, summary: { conversations_imported: 1, messages_imported: 2 } };
      },
      sendDeliveryStatusMessage: async (tabId, message) => {
        calls.push(["status", tabId, DELIVERY_STATUS_MESSAGE_TYPE, message]);
      },
      sendDownloadMessage: async (tabId, capturedPayload) => {
        calls.push(["download", tabId, capturedPayload]);
      },
    },
  );

  assert.deepEqual(result, { delivered: "native" });
  assert.deepEqual(calls, [
    ["capture", 7],
    ["native", NATIVE_HOST_NAME, payload],
    [
      "status",
      7,
      DELIVERY_STATUS_MESSAGE_TYPE,
      "Imported 1 conversations and 2 messages into AI Chat History Search.",
    ],
  ]);
});

test("captureAndDeliver falls back to JSON download when native host is unavailable", async () => {
  const payload = { conversations: [{ conversation_id: "abc-123" }] };
  const calls = [];

  const result = await captureAndDeliver(
    { id: 7, url: "https://chatgpt.com/c/abc-123" },
    {
      sendCaptureMessage: async (tabId) => {
        calls.push(["capture", tabId]);
        return { ok: true, payload };
      },
      injectContentScript: async (tabId) => calls.push(["inject", tabId]),
      sendNativePayload: async () => {
        throw new Error("host not installed");
      },
      sendDeliveryStatusMessage: async (tabId, message) => {
        calls.push(["status", tabId, message]);
      },
      sendDownloadMessage: async (tabId, capturedPayload) => {
        calls.push(["download", tabId, DOWNLOAD_MESSAGE_TYPE, capturedPayload]);
      },
    },
  );

  assert.equal(result.delivered, "download");
  assert.equal(result.fallback_reason, "host not installed");
  assert.deepEqual(calls, [
    ["capture", 7],
    ["download", 7, DOWNLOAD_MESSAGE_TYPE, payload],
  ]);
});

test("captureAndDeliver injects the content script when the first capture message misses", async () => {
  const payload = { conversations: [{ conversation_id: "abc-123" }] };
  const calls = [];
  let firstCapture = true;

  const result = await captureAndDeliver(
    { id: 7, url: "https://chatgpt.com/c/abc-123" },
    {
      sendCaptureMessage: async (tabId) => {
        calls.push(["capture", tabId]);
        if (firstCapture) {
          firstCapture = false;
          throw new Error("receiving end does not exist");
        }
        return { ok: true, payload };
      },
      injectContentScript: async (tabId) => calls.push(["inject", tabId]),
      sendNativePayload: async () => calls.push(["native"]),
      sendDeliveryStatusMessage: async (tabId, message) => calls.push(["status", tabId, message]),
      sendDownloadMessage: async (tabId) => calls.push(["download", tabId]),
    },
  );

  assert.deepEqual(result, { delivered: "native" });
  assert.deepEqual(calls, [
    ["capture", 7],
    ["inject", 7],
    ["capture", 7],
    ["native"],
    ["status", 7, "Captured for AI Chat History Search."],
  ]);
});

test("captureAndDeliver skips non-ChatGPT tabs", async () => {
  const result = await captureAndDeliver(
    { id: 7, url: "https://example.com/c/abc-123" },
    {
      sendCaptureMessage: async () => {
        throw new Error("should not capture");
      },
    },
  );

  assert.deepEqual(result, { delivered: "skipped" });
});

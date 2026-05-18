const test = require("node:test");
const assert = require("node:assert/strict");

const {
  buildCapturePayload,
  conversationIdFromUrl,
  normalizeTitle,
  safeFileSegment,
} = require("./content-script.js");

test("conversationIdFromUrl extracts ChatGPT conversation ids", () => {
  assert.equal(conversationIdFromUrl("https://chatgpt.com/c/abc-123?model=gpt-5"), "abc-123");
  assert.equal(conversationIdFromUrl("https://chat.openai.com/c/legacy-id"), "legacy-id");
  assert.equal(conversationIdFromUrl("https://chatgpt.com/"), null);
});

test("buildCapturePayload creates web_session_capture JSON", () => {
  const payload = buildCapturePayload({
    conversationId: "abc-123",
    title: "Enterprise search - ChatGPT",
    url: "https://chatgpt.com/c/abc-123",
    capturedAt: "2026-05-18T00:00:00.000Z",
    messages: [
      { role: "user", text: "find this later" },
      { role: "assistant", text: "stored locally" },
      { role: "assistant", text: "   " },
    ],
  });

  assert.deepEqual(payload, {
    conversations: [
      {
        source_type: "web_session_capture",
        service: "chatgpt",
        conversation_id: "abc-123",
        title: "Enterprise search",
        url: "https://chatgpt.com/c/abc-123",
        canonical_url: "https://chatgpt.com/c/abc-123",
        captured_at: "2026-05-18T00:00:00.000Z",
        capture_status: "complete",
        account_label: "ChatGPT Web session",
        workspace_label: "ChatGPT",
        permission_scope: "user_initiated_web_session_capture",
        messages: [
          { role: "user", index: 0, text: "find this later" },
          { role: "assistant", index: 1, text: "stored locally" },
        ],
      },
    ],
  });
});

test("buildCapturePayload marks title-only captures", () => {
  const payload = buildCapturePayload({
    conversationId: "abc-123",
    title: "",
    capturedAt: "2026-05-18T00:00:00.000Z",
    messages: [],
  });

  assert.equal(payload.conversations[0].title, "Untitled ChatGPT conversation");
  assert.equal(payload.conversations[0].capture_status, "title_only");
});

test("safeFileSegment removes unsafe filename characters", () => {
  assert.equal(safeFileSegment("abc/123:?*"), "abc-123");
  assert.equal(normalizeTitle("  Planning | ChatGPT  "), "Planning");
});

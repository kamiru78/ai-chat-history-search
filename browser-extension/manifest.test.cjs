const test = require("node:test");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

const manifest = JSON.parse(
  fs.readFileSync(path.join(__dirname, "manifest.json"), "utf8"),
);
const expectedExtensionId = "bkhaamaobenpdacdahbpgeoogkdpeilc";

test("manifest limits host permissions to ChatGPT domains", () => {
  assert.deepEqual(manifest.host_permissions, [
    "https://chatgpt.com/*",
    "https://chat.openai.com/*",
  ]);
  assert.equal(JSON.stringify(manifest).includes("<all_urls>"), false);
});

test("manifest does not request browser history or cookie access", () => {
  assert.deepEqual(manifest.permissions.sort(), [
    "activeTab",
    "nativeMessaging",
    "scripting",
  ]);
  assert.equal(manifest.permissions.includes("history"), false);
  assert.equal(manifest.permissions.includes("cookies"), false);
  assert.equal(manifest.permissions.includes("webRequest"), false);
});

test("manifest key keeps the unpacked extension id stable", () => {
  const publicKey = Buffer.from(manifest.key, "base64");
  const hex = crypto.createHash("sha256").update(publicKey).digest("hex").slice(0, 32);
  const extensionId = hex.replace(/[0-9a-f]/g, (char) =>
    String.fromCharCode("a".charCodeAt(0) + Number.parseInt(char, 16)),
  );

  assert.equal(extensionId, expectedExtensionId);
});

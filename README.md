# AI Chat History Search

ChatGPT、Claude、Gemini のブラウザ履歴をローカルで読み取り、横断検索するためのデスクトップアプリPoCです。

現在はTauri UIに進む前段階として、Rust CLIで履歴スキャン、SQLite保存、タイトル/URL検索を検証します。

## 現在の構成

```text
apps/
  desktop/               # Tauri + React の最小検索UI
browser-extension/       # ChatGPT Web Session Capture用の最小Chrome拡張
crates/
  ai-chat-history-core/  # 履歴スキャン、URL分類、SQLite/FTS、検索
  ai-chat-history-cli/   # scan/search CLI
```

## 前提

Rust toolchain が必要です。

```text
cargo --version
rustc --version
```

## 使い方

ブラウザ履歴から対象AIチャットのURLとタイトルを取り込みます。

```sh
cargo run -p ai-chat-history -- scan
```

検索します。

```sh
cargo run -p ai-chat-history -- search "OAuth"
```

公式エクスポートファイルをDBへ書き込まずにプレビューします。

```sh
cargo run -p ai-chat-history -- preview-official-export ~/Downloads/openai.zip
cargo run -p ai-chat-history -- preview-official-export ~/Downloads/claude.zip
cargo run -p ai-chat-history -- preview-official-export ~/Downloads/gemini.zip
```

デフォルトのDB保存先は次の通りです。

```text
~/Library/Application Support/ai-chat-history-search/history.sqlite3
```

検証用にDBパスを指定する場合:

```sh
cargo run -p ai-chat-history -- --database ./.ai-chat-history/history.sqlite3 scan
cargo run -p ai-chat-history -- --database ./.ai-chat-history/history.sqlite3 search "契約書"
```

## デスクトップUI

Tauri + Reactの最小UIを起動します。

```sh
cd apps/desktop
npm install
npm run tauri:dev
```

フロントエンドだけを検証する場合:

```sh
cd apps/desktop
npm run build
```

Tauri側のRust commandだけを検証する場合:

```sh
cargo check -p ai-chat-history-desktop
```

## Web Session Capture 拡張

ChatGPTで現在開いている会話を、Web Session Capture payloadとして取得する最小Chrome拡張です。

1. Chromeの `chrome://extensions` を開く。
2. Developer modeを有効にする。
3. `Load unpacked` で、このリポジトリの `browser-extension/` を選ぶ。
4. `https://chatgpt.com/c/...` の会話ページを開き、拡張ボタンを押す。
5. Native Messaging host が未登録の間は、フォールバックとしてダウンロードされた `web-session-capture-*.json` をデスクトップUIの `Web Session` 取り込みから読み込む。

拡張は `https://chatgpt.com/*` と `https://chat.openai.com/*` だけで動作し、ブラウザ履歴権限や `<all_urls>` 権限は使いません。Native Messagingは、今後デスクトップアプリへ直接取り込む導線用です。

デスクトップバイナリはChrome Native Messagingのstdio hostとして起動できます。拡張IDは `bkhaamaobenpdacdahbpgeoogkdpeilc` に固定されるため、デスクトップUIの `Native登録` を押すとChrome用host manifestを登録できます。CLIで登録する場合は次を使います。

```sh
./ai-chat-history-desktop --install-chrome-native-messaging-host
```

デスクトップUIの `Native登録` はhost manifestを書き込み、`確認` は現在のmanifestがこのデスクトップ実行ファイルと指定した拡張IDを向いているかを読み戻します。`ChatGPTを更新` はNative host登録を確認してChatGPT Webを開きます。現在の最小実装では、会話ページで拡張ボタンを押すと、その会話がNative Messaging経由で直接取り込まれます。

## 検索仕様メモ

- SQLite FTS5を主検索に使います。
- 日本語の部分一致や `Claude 要件定義` のような複合検索は、語句ごとのLIKE fallbackで補完します。
- trigram tokenizerや日本語tokenizerは、実履歴で検索漏れやランキング品質の問題が残る場合に検討します。

## 次にやること

- `npm run tauri:dev` でTauri実アプリ上のscan/searchを確認する
- 検索結果からURLを開く処理を作る
- サービス別・ブラウザ別フィルタを作る
- インデックス状況とエラー表示を整える

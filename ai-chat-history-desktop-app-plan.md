# AIチャット横断検索デスクトップアプリ 開発計画

## 1. 目的

ChatGPT、Claude、Gemini の会話履歴を、サービス横断で検索できるデスクトップアプリを開発する。

初期版では、ブラウザ履歴に残る会話タイトルとURLを検索対象にする。将来的には、ブラウザ拡張機能を追加し、ユーザーが開いた会話本文もローカルに保存・全文検索できるようにする。

重要な方針は次の通り。

- 手動エクスポートを前提にしない。
- 検索データは原則としてローカルに保存する。
- 初期MVPではデスクトップアプリ単体で成立させる。
- 本文検索は、後続フェーズでブラウザ拡張機能を追加して実現する。
- 過去の全会話を無理に自動取得せず、ユーザーが開いた会話から安全にインデックスする。
- ChatGPT / Claude / Gemini 以外のページにはアクセスしない設計にする。

## 2. 背景

ChatGPT、Claude、Gemini はそれぞれ独自の履歴検索機能を持つが、3サービスを横断して検索する標準機能はない。

また、各サービスのデータエクスポート機能を使えば会話本文を取得できる場合があるが、手動操作が必要であり、継続利用には向かない。

一方、ブラウザ履歴には会話ページのタイトル、URL、最終訪問時刻が残る。タイトル検索だけであれば、ブラウザ履歴をローカルで読み取り、ChatGPT / Claude / Gemini の会話URLだけを抽出することで、比較的シンプルに横断検索を実現できる。

本文検索については、ブラウザ履歴には本文が含まれないため、別途ブラウザ拡張機能などで表示中の会話本文を取得し、ローカルDBに保存する必要がある。

## 3. 想定ユーザー

主なユーザーは、複数のAIチャットサービスを日常的に使い分けている個人または開発者。

想定される利用シーンは次の通り。

- 以前ChatGPTで相談した設計方針を探したい。
- Claudeで作った文章案を再度開きたい。
- Geminiで調べた旅行計画や調査メモを探したい。
- どのAIサービスで話したか忘れたが、キーワードから探したい。
- サービスごとの履歴画面を開かず、一つの検索窓から探したい。

## 4. スコープ

### 4.1 MVPのスコープ

MVPでは、デスクトップアプリ単体で次を実現する。

- ローカルのブラウザ履歴DBを読み取る。
- ChatGPT / Claude / Gemini の会話URLを抽出する。
- 会話タイトル、URL、最終訪問日時、ブラウザ名、プロファイル名をローカルDBに保存する。
- タイトルとURLを対象にキーワード検索できる。
- 検索結果から元の会話URLを開ける。
- 完全ローカルで動作する。
- クラウド同期や外部送信を行わない。

### 4.2 本文検索フェーズのスコープ

後続フェーズでは、ブラウザ拡張機能を追加して次を実現する。

- ChatGPT / Claude / Gemini の会話ページだけでcontent scriptを実行する。
- 表示中の会話本文を抽出する。
- タイトル、URL、会話ID、本文、ロール、取得日時をデスクトップアプリに送る。
- ローカルDBに本文を保存する。
- SQLite FTS5などで本文全文検索を行う。
- 本文取得済み会話とタイトルのみ会話を区別して表示する。

### 4.3 非スコープ

初期段階では次をやらない。

- 手動エクスポートファイルの取り込みを主方式にすること。
- ChatGPT / Claude / Gemini の非公開APIを直接叩くこと。
- ログイン済みブラウザを自動操作して過去会話を大量スクレイピングすること。
- 会話本文を外部サーバーに送信すること。
- セマンティック検索、ベクトル検索、LLM要約検索。
- チーム共有、マルチユーザー管理。
- モバイルアプリ対応。

## 5. 基本方針

推奨アーキテクチャは次の通り。

```text
Phase 1:
  Desktop App only

Phase 2:
  Desktop App + Browser Extension
```

デスクトップアプリを検索本体とし、ブラウザ拡張機能は本文取得の補助コンポーネントに限定する。

理由は次の通り。

- デスクトップアプリなら複数ブラウザ、複数プロファイルを横断しやすい。
- ローカルDB、検索UI、暗号化、バックアップなどをアプリ側で一元管理できる。
- 拡張機能に過剰な履歴権限を与えずに済む。
- 本文取得は対象サイトに限定したcontent scriptで実装できる。
- 将来、拡張機能なしのタイトル検索モードと、拡張機能ありの本文検索モードを併存できる。

## 6. 必要な追加調査

開発前、またはMVP実装中に調査すべき項目を以下にまとめる。

### 6.1 ブラウザ履歴DBの保存場所

対象OSごとに、主要ブラウザの履歴DBパスを調査する。

対象ブラウザ候補:

- Google Chrome
- Microsoft Edge
- Brave
- Arc
- Chromium
- Firefox
- Safari

調査項目:

- 履歴DBのファイルパス
- プロファイルディレクトリ構造
- 履歴テーブルのスキーマ
- 時刻フォーマット
- 読み取り中のDBロックへの対応
- 履歴削除、シークレットモード、プロファイル分離の挙動
- OSごとの権限要求

### 6.2 対象サービスのURLパターン

会話IDを安定して抽出するため、各サービスのURLパターンを調査する。

暫定候補:

```text
ChatGPT:
  https://chatgpt.com/c/{conversation_id}
  https://chat.openai.com/c/{conversation_id}

Claude:
  https://claude.ai/chat/{conversation_id}

Gemini:
  https://gemini.google.com/app/{conversation_id}
  https://gemini.google.com/app
```

調査項目:

- 会話URLの形式
- リダイレクトの有無
- タイトルの付き方
- ブラウザ履歴に残るタイトル
- 会話IDがURLに含まれないケース
- ワークスペース、プロジェクト、共有リンクなどの特殊URL

### 6.3 ブラウザ拡張機能の権限設計

本文検索フェーズに向けて、最小権限の拡張機能設計を調査する。

調査項目:

- Manifest V3のcontent script仕様
- host_permissionsの最小化
- tabs権限なしで現在URLとdocument.titleを扱える範囲
- history権限を使わない設計の可否
- Chrome / Edge / Brave / Arcでの互換性
- Firefox WebExtensionsとの差異
- Safari Web Extension対応の難易度
- Chrome Web Store / Edge Add-ons / Firefox Add-onsの審査ポリシー

### 6.4 Native Messaging / ローカル通信

拡張機能とデスクトップアプリの通信方式を調査する。

候補:

- Native Messaging
- localhost HTTP server
- WebSocket over localhost
- Custom URL scheme
- 一時ファイル経由

比較項目:

- 導入のしやすさ
- セキュリティ
- OSごとの設定方法
- ブラウザごとの対応
- ストア審査への影響
- 開発・デバッグの容易さ

推奨候補はNative Messaging。ただしMVP検証ではlocalhost通信の方が実装が速い可能性がある。

### 6.5 各サービスのDOM構造

本文抽出フェーズでは、各サービスのDOM構造を調査する必要がある。

調査項目:

- ユーザーメッセージとアシスタントメッセージの識別方法
- 会話タイトルの取得方法
- コードブロックの取得方法
- Markdown構造の保持
- 画像、添付ファイル、表、数式などの扱い
- メッセージの遅延ロード
- スクロールしないと過去メッセージがDOMに存在しないケース
- SPA遷移時のURL変更検知
- MutationObserverで検知すべき変更

### 6.6 プライバシー・セキュリティ

本文を扱う場合は特に重要。

調査項目:

- ローカルDBの暗号化
- OSキーチェーン連携
- アプリ内検索インデックスの暗号化可否
- バックアップ対象から除外するかどうか
- ユーザーによるデータ削除機能
- 特定サービスだけ無効化する設定
- 特定会話だけ保存除外する設定
- 機密情報を含む本文の扱い
- 企業利用時のポリシー対応

### 6.7 配布・署名・自動アップデート

対象OSに応じて調査する。

調査項目:

- macOS notarization
- Windows code signing
- Linux AppImage / deb / rpm
- 自動アップデート方式
- Tauri / Electron / SwiftUI / .NET MAUI等の配布手段
- 拡張機能との同時インストール導線

## 7. 設計

## 7.1 全体アーキテクチャ

### MVP

```text
+----------------------+
| Desktop App          |
|----------------------|
| Search UI            |
| Browser History Scan |
| SQLite / FTS         |
| URL Opener           |
+----------------------+
          |
          v
+----------------------+
| Local Browser Data   |
| Chrome / Edge / etc. |
+----------------------+
```

### 本文検索対応後

```text
+-------------------------+          +----------------------+
| Browser Extension       |          | Desktop App          |
|-------------------------|          |----------------------|
| Content Script          |  ----->  | Local Receiver       |
| DOM Extractor           |          | SQLite / FTS         |
| Page Change Detector    |          | Search UI            |
+-------------------------+          +----------------------+
         |
         v
+-------------------------+
| ChatGPT / Claude /      |
| Gemini web pages        |
+-------------------------+
```

## 7.2 コンポーネント構成

```text
desktop-app/
  src/
    app/
      main.ts
      settings.ts
    scanner/
      browserRegistry.ts
      chromiumHistoryScanner.ts
      firefoxHistoryScanner.ts
      safariHistoryScanner.ts
      urlClassifier.ts
    db/
      schema.sql
      migrations/
      repository.ts
      fts.ts
    search/
      queryParser.ts
      ranking.ts
      snippets.ts
    ui/
      SearchWindow.tsx
      ResultList.tsx
      Settings.tsx
    privacy/
      encryption.ts
      retention.ts
    extension-bridge/
      nativeMessaging.ts
      localhostReceiver.ts

browser-extension/
  src/
    manifest.json
    background.ts
    content/
      index.ts
      routeWatcher.ts
      extractors/
        chatgpt.ts
        claude.ts
        gemini.ts
    bridge/
      nativeMessagingClient.ts
```

## 7.3 データモデル

### conversations

```sql
CREATE TABLE conversations (
  id TEXT PRIMARY KEY,
  service TEXT NOT NULL,
  conversation_id TEXT,
  title TEXT,
  url TEXT NOT NULL,
  canonical_url TEXT,
  browser TEXT,
  profile TEXT,
  first_seen_at TEXT,
  last_seen_at TEXT,
  body_captured_at TEXT,
  has_body INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
```

### messages

```sql
CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL,
  service TEXT NOT NULL,
  role TEXT,
  message_index INTEGER,
  text TEXT NOT NULL,
  html TEXT,
  captured_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (conversation_id) REFERENCES conversations(id)
);
```

### conversation_visits

```sql
CREATE TABLE conversation_visits (
  id TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL,
  browser TEXT,
  profile TEXT,
  visited_at TEXT NOT NULL,
  source TEXT NOT NULL,
  FOREIGN KEY (conversation_id) REFERENCES conversations(id)
);
```

### FTS

MVPではタイトル検索用、本文検索フェーズでは本文も対象にする。

```sql
CREATE VIRTUAL TABLE conversations_fts USING fts5(
  title,
  url,
  service,
  content='conversations',
  content_rowid='rowid'
);

CREATE VIRTUAL TABLE messages_fts USING fts5(
  title,
  text,
  service,
  content=''
);
```

## 7.4 URL正規化

同じ会話が複数URLで記録される可能性があるため、正規化を行う。

正規化ルール例:

- query stringを原則削除する。
- trailing slashを揃える。
- `chat.openai.com` と `chatgpt.com` の扱いを統一する。
- conversation_idを抽出できる場合は主キーの一部に使う。
- conversation_idが取れない場合はcanonical_urlを使う。
- GeminiのようにURLだけで会話IDが安定しないケースは、タイトルと訪問日時を併用して扱う。

## 7.5 サービス判定

```text
chatgpt.com/c/       -> ChatGPT
chat.openai.com/c/   -> ChatGPT
claude.ai/chat/      -> Claude
gemini.google.com/app -> Gemini
```

判定結果はserviceカラムに保存する。

## 7.6 検索仕様

MVPの検索対象:

- title
- url
- service
- browser
- profile

本文検索フェーズの検索対象:

- title
- url
- message text
- role
- service

検索結果の表示項目:

```text
Service icon
Title
Matched snippet
URL
Last visited at
Browser / Profile
Body indexed status
```

検索例:

```text
OAuth
Claude 要件定義
Gemini 京都
ChatGPT 契約書
"refresh token"
```

## 7.7 ランキング

MVPの簡易ランキング:

1. title完全一致
2. title部分一致
3. URL一致
4. 最近訪問した順
5. 本文取得済みを優先

本文検索フェーズ:

1. title一致
2. userメッセージ一致
3. assistantメッセージ一致
4. snippetの一致密度
5. 最近訪問した順

## 7.8 本文抽出設計

本文抽出は拡張機能のcontent scriptで行う。

主な処理:

- 対象サイト上でのみ実行する。
- DOMからメッセージ単位で抽出する。
- user / assistant / system相当のroleを可能な範囲で判定する。
- document.titleとlocation.hrefを同時に送る。
- MutationObserverで本文の更新を検知する。
- debounceして過剰送信を避ける。
- 同一会話の重複メッセージをアプリ側で統合する。
- 本文が未完全な可能性がある場合はcapture_statusをpartialにする。

送信データ例:

```json
{
  "service": "chatgpt",
  "url": "https://chatgpt.com/c/...",
  "title": "OAuth設計レビュー",
  "captured_at": "2026-05-14T10:00:00+09:00",
  "capture_status": "partial",
  "messages": [
    {
      "role": "user",
      "index": 0,
      "text": "OAuthの設計をレビューしてください"
    },
    {
      "role": "assistant",
      "index": 1,
      "text": "以下の観点で確認します..."
    }
  ]
}
```

## 7.9 本文取得の限界

本文検索には以下の制約がある。

- まだ開いていない過去会話の本文は取得できない。
- 画面に表示されていない古いメッセージはDOM上に存在しない可能性がある。
- 各サービスのDOM変更で抽出ロジックが壊れる可能性がある。
- 添付ファイル、画像、表、コードブロックの扱いは追加対応が必要。
- サービス側の仕様変更に継続対応が必要。

したがって、本文検索のプロダクト仕様は次のようにする。

```text
本文検索は「このアプリ導入後に開いた会話」および
「ユーザーが明示的に開いて本文取得された過去会話」を対象とする。
```

## 7.10 プライバシー設計

必須方針:

- データはローカル保存。
- 外部送信なし。
- ユーザーがDBを削除できる。
- サービス別にインデックスを無効化できる。
- 本文保存を無効化できる。
- タイトル検索のみモードを用意する。
- 拡張機能は対象ドメインだけに限定する。
- `<all_urls>` 権限は使わない。
- `history` 権限は原則使わない。
- 本文検索を使う場合は明示的にオンにする。

設定項目例:

```text
[ ] ChatGPTを対象にする
[ ] Claudeを対象にする
[ ] Geminiを対象にする

[ ] 本文を保存する
[ ] コードブロックを保存する
[ ] 添付ファイル名を保存する

[ ] ローカルDBを暗号化する
[ ] 終了時に一時データを削除する
[ ] 指定日数より古い本文を削除する
```

## 7.11 UI設計

基本UIはSpotlight / Raycast風の検索窓とする。

主な画面:

- クイック検索ウィンドウ
- 検索結果リスト
- 会話詳細プレビュー
- 設定画面
- インデックス状況画面
- プライバシー設定画面

検索結果例:

```text
[ChatGPT] OAuth設計レビュー
本文あり / 最終訪問: 2026-05-14 / Chrome Default
... refresh token のローテーションは ...

[Claude] 採用面接の質問設計
タイトルのみ / 最終訪問: 2026-05-10 / Arc Profile 1
https://claude.ai/chat/...
```

## 7.12 技術スタック決定

### デスクトップアプリ

採用する構成:

```text
Tauri + TypeScript + Rust + SQLite
```

役割分担:

- Rust: ブラウザ履歴DBの読み取り、一時コピー、URL分類、SQLite/FTS、検索API、Native Messaging host候補。
- TypeScript: Tauriフロントエンド、検索UI、設定UI、ブラウザ拡張機能。
- SQL: SQLiteスキーマ、migration、FTS定義。

この方針では、最初のPoCをRust CLIとして作り、その後に同じRustロジックをTauriアプリから呼び出す。

候補として比較した構成:

- Tauri + TypeScript + Rust
- Electron + TypeScript
- Flutter + Dart
- SwiftUI for macOS
- .NET MAUI
- Python + PySide

採用理由:

- Electronより軽量。
- ローカルファイルアクセスとSQLiteとの相性がよい。
- UIをWeb技術で実装できる。
- クロスプラットフォーム展開しやすい。
- 将来的なNative Messaging host実装にも向いている。
- Rust CLIで作った履歴スキャン、DB、検索ロジックをデスクトップアプリに再利用しやすい。
- ブラウザ履歴DB、ローカルDB、OS権限など、MVPの難所がUIではなくローカル処理側にある。
- TypeScriptをTauri UIとブラウザ拡張機能で共通利用できる。

採用しない候補の判断:

- Electron + TypeScript: 実装速度は高いが、Chromium/Node.js同梱により常駐検索アプリとしては重くなりやすい。
- Flutter + Dart: UI品質は高いが、履歴DB読み取り、Native Messaging、OS固有処理ではplatform channelや補助バイナリが必要になりやすい。採用する場合もFlutter UI + Rust coreが現実的だが、構成が複雑になる。
- SwiftUI for macOS: macOS限定であれば有力だが、Windows/Linux対応や拡張機能連携を考えると初期方針に合わない。
- .NET MAUI: クロスプラットフォーム対応は可能だが、このプロジェクトのTypeScript拡張機能やRust系ローカル処理との接続メリットが小さい。
- Python + PySide: PoCは速いが、配布、署名、常駐アプリ、Native Messaging hostとしての扱いで後から負債化しやすい。

### DB / 検索

推奨:

```text
SQLite + FTS5
```

理由:

- ローカル完結。
- 追加サーバー不要。
- タイトル検索にも本文検索にも使える。
- バックアップや移行が容易。
- MVPに十分な性能が見込める。

MVP時点の日本語検索方針:

- SQLite FTS5を主検索に使う。
- FTS5標準tokenizerだけでは、日本語の部分一致や `Claude 要件定義` のようなサービス名+日本語語句の複合検索が弱い。
- MVPではLIKE fallbackを語句ごとのAND検索として実装し、タイトル、URL、service、browser、profileを横断して補完する。
- trigram tokenizerや日本語tokenizerは、実履歴で検索漏れやランキング品質の問題が残る場合に追加検討する。

### ブラウザ拡張

推奨:

```text
Manifest V3 + TypeScript
```

初期対象:

- Chrome
- Edge
- Brave
- Arc

後続対象:

- Firefox
- Safari

## 8. TODO

## 8.0 直近の作業ボード

現在はRust CLI PoCを進行中。

実装済み:

- [x] Cargo workspaceを作成する。
- [x] `ai-chat-history-core` crateを作成する。
- [x] `ai-chat-history` CLI crateを作成する。
- [x] URL分類器を作る。
- [x] Chrome / Edge / Brave / ArcのmacOSプロファイル検出処理を作る。
- [x] Chromium系History DBを一時コピーして読む処理を作る。
- [x] SQLiteスキーマ、FTS、upsert、検索処理の初期実装を作る。
- [x] `ai-chat-history scan` コマンドを作る。
- [x] `ai-chat-history search "検索語"` コマンドを作る。
- [x] ビルド生成物とローカルDBを除外する `.gitignore` を作る。

未検証・次にやる:

- [x] Rust toolchainを導入する。
- [x] `cargo fmt` を実行する。
- [x] `cargo test` を実行する。
- [x] `cargo check` を実行する。
- [x] 実際のChrome History DBで `ai-chat-history scan` を実行する。
- [x] 実履歴で `ai-chat-history search "検索語"` を実行して基本動作を確認する。
- [x] FTS5だけでは弱い日本語検索ケースを洗い出す。
- [x] 必要ならLIKE fallback、trigram tokenizer、日本語tokenizerの優先順位を決める。
- [x] 日本語部分一致とサービス名+日本語語句の検索挙動をテストで固定する。
- [x] 実履歴DBでUI化判断に必要な母数を確認する。
  - unique conversations: 315
  - visits: 326
  - profiles: Arc Default, Chrome Profile 2
  - Japanese-looking titles: 92
- [x] Tauri + TypeScriptの最小デスクトップUIを追加する。
- [x] Tauri commandからRust coreのscan/searchを呼べるようにする。
- [x] `npm run build` でフロントエンドを検証する。
- [x] `cargo check -p ai-chat-history-desktop` でTauri command境界を検証する。

## 8.1 Phase 0: 調査・検証

- [x] Rust CLIプロジェクトを先に作る方針でリポジトリ構成を決める。
- [x] RustからSQLite FTS5を使うライブラリ候補を確認する。
- [x] RustでChrome History DBを一時コピーして読めるか検証する。
- [ ] ChromeのHistory DBパスとスキーマを確認する。
- [ ] EdgeのHistory DBパスとスキーマを確認する。
- [ ] BraveのHistory DBパスとスキーマを確認する。
- [ ] ArcのHistory DBパスとスキーマを確認する。
- [ ] Firefoxの履歴DBスキーマを確認する。
- [ ] Safari履歴DBのアクセス可否を確認する。
- [ ] ChatGPTの会話URLパターンを確認する。
- [ ] Claudeの会話URLパターンを確認する。
- [ ] Geminiの会話URLパターンを確認する。
- [ ] 各サービスでブラウザ履歴に残るtitleを確認する。
- [x] SQLite FTS5で日本語検索がどの程度使えるか検証する。
- [x] 日本語検索のためにtrigram tokenizer等が必要か検証する。
- [ ] macOS / Windows / Linuxで履歴DB読み取り権限を確認する。
- [ ] Tauriで履歴DBを安全に読み取れるか検証する。
- [ ] Tauri commandでRustの検索APIをTypeScript UIから呼べることを確認する。
- [ ] Flutter採用時に必要になるplatform channel範囲を整理し、Tauri採用判断の根拠として残す。

## 8.2 Phase 1: Rust CLI PoC

- [x] Rust CLIのプロジェクト雛形を作成する。
- [x] `ai-chat-history scan` コマンドを作る。
- [x] `ai-chat-history search "検索語"` コマンドを作る。
- [x] SQLiteスキーマを作成する。
- [x] DB migration機構を作る。
- [x] ブラウザプロファイル検出処理を作る。
- [x] Chromium系History DB読み取り処理を作る。
- [x] DBを直接読まず、一時コピーして読む処理を作る。
- [x] URL分類器を作る。
- [x] 会話ID抽出処理を作る。
- [x] URL正規化処理を作る。
- [x] conversationsテーブルへupsertする。
- [x] FTSインデックスを作る。
- [x] CLIからタイトル/URL検索できるようにする。
- [x] 日本語タイトル検索の実用性をテストで確認する。
- [x] 日本語タイトル検索の実用性を実履歴で追加確認する。
- [x] CLI PoCの結果をもとにUI化する価値を判断する。

## 8.3 Phase 2: Tauri MVP デスクトップアプリ

- [x] Tauri + TypeScriptのプロジェクト雛形を作成する。
- [x] Rust CLIで作ったスキャン/検索ロジックをTauriから再利用できる構成にする。
- [x] Tauri commandとして検索APIを公開する。
- [x] Tauri commandとしてインデックス再構築APIを公開する。
- [x] 検索UIを作る。
- [ ] 検索結果からURLを開く処理を作る。
- [ ] サービス別フィルタを作る。
- [ ] ブラウザ別フィルタを作る。
- [x] インデックス再構築ボタンを作る。
- [ ] インデックス状況画面を作る。
- [ ] エラーログ表示を作る。
- [ ] ローカルDB削除機能を作る。
- [x] READMEとセットアップ手順を書く。

## 8.4 Phase 3: 本文検索用ブラウザ拡張

- [ ] Manifest V3の雛形を作る。
- [ ] host_permissionsを対象AIサービスだけに限定する。
- [ ] ChatGPT用content scriptを作る。
- [ ] Claude用content scriptを作る。
- [ ] Gemini用content scriptを作る。
- [ ] SPAのURL変更検知を実装する。
- [ ] document.title変更検知を実装する。
- [ ] MutationObserverによる本文変更検知を実装する。
- [ ] debounce処理を入れる。
- [ ] メッセージ単位の抽出処理を作る。
- [ ] role判定処理を作る。
- [ ] コードブロック抽出処理を検証する。
- [ ] Native Messagingまたはlocalhost通信を実装する。
- [ ] デスクトップアプリ側の受信APIを作る。
- [ ] 本文保存のオン/オフ設定を作る。
- [ ] 本文保存前のプライバシー説明画面を作る。
- [ ] messagesテーブルへの保存処理を作る。
- [ ] messages_ftsを作る。
- [ ] 本文検索UIを拡張する。
- [ ] 検索結果snippetを生成する。
- [ ] 本文取得済み/未取得の表示を作る。

## 8.5 Phase 4: 品質改善

- [ ] 重複会話の統合ロジックを改善する。
- [ ] 同じ会話のタイトル変更に追従する。
- [ ] メッセージ重複排除を改善する。
- [ ] 部分取得と完全取得の状態管理を作る。
- [ ] 長文会話の検索性能を測定する。
- [ ] DBサイズ肥大化への対策を入れる。
- [ ] retention設定を作る。
- [ ] サービス別の抽出失敗ログを作る。
- [ ] 抽出ロジックの自動テストを作る。
- [ ] DOM変更に備えたセレクタのフォールバックを作る。
- [ ] 日本語検索品質を改善する。
- [ ] 検索ハイライトを実装する。
- [ ] キーボード操作を改善する。
- [ ] グローバルショートカットを実装する。
- [ ] メニューバー/タスクトレイ常駐を実装する。

## 8.6 Phase 5: 配布・運用

- [ ] macOSビルドを作る。
- [ ] Windowsビルドを作る。
- [ ] Linuxビルドを作る。
- [ ] macOS notarizationを設定する。
- [ ] Windows code signingを設定する。
- [ ] 自動アップデート方式を決める。
- [ ] クラッシュログの扱いを決める。
- [ ] プライバシーポリシーを書く。
- [ ] 拡張機能ストア申請に必要な説明文を作る。
- [ ] 権限利用理由を明文化する。
- [ ] オンボーディングを作る。
- [ ] 初回スキャン前の説明画面を作る。
- [ ] ユーザーが全データを削除できる導線を作る。

## 9. 受け入れ基準

## 9.1 MVP

MVP完了条件:

- [ ] Chrome系ブラウザの履歴からChatGPT / Claude / Geminiの会話を抽出できる。
- [ ] タイトル、URL、サービス名、最終訪問日時がDBに保存される。
- [ ] キーワードでタイトル検索できる。
- [ ] 検索結果から元の会話を開ける。
- [ ] 複数プロファイルを扱える。
- [ ] データが外部送信されない。
- [ ] ローカルDBをユーザーが削除できる。
- [ ] インデックス再構築ができる。

## 9.2 本文検索版

本文検索版の完了条件:

- [ ] 拡張機能が対象3サービスのページだけで動作する。
- [ ] 表示中の会話本文を抽出できる。
- [ ] 本文がローカルDBに保存される。
- [ ] 本文全文検索ができる。
- [ ] 本文取得済み会話と未取得会話を区別できる。
- [ ] 本文保存をユーザーが無効化できる。
- [ ] 本文データを削除できる。
- [ ] 拡張機能が過剰な権限を要求しない。

## 10. 主なリスクと対策

### 10.1 履歴DBの読み取り失敗

原因:

- ブラウザがDBをロックしている。
- OS権限が足りない。
- プロファイルパスが異なる。

対策:

- History DBを一時ファイルにコピーしてから読む。
- ブラウザごとのパス検出を設定で上書き可能にする。
- 読み取り失敗をUIで説明する。

### 10.2 本文抽出ロジックの破損

原因:

- ChatGPT / Claude / GeminiのDOM変更。
- SPA構造の変更。
- メッセージ描画方式の変更。

対策:

- サービスごとにextractorを分離する。
- DOMセレクタのフォールバックを複数用意する。
- 抽出失敗率をローカルで可視化する。
- 本文検索を必須機能にせず、タイトル検索でも使える設計にする。

### 10.3 プライバシー懸念

原因:

- 本文には機密情報が含まれる可能性が高い。
- 拡張機能の権限が強く見える。
- ユーザーが何を保存しているか不安になる。

対策:

- ローカル保存を明示する。
- 外部送信しない。
- 本文保存は明示的なオプトインにする。
- 対象ドメインだけに権限を限定する。
- データ削除機能を目立つ場所に置く。

### 10.4 日本語検索品質

原因:

- SQLite FTS5の標準tokenizerでは日本語の分かち書きが弱い可能性がある。

対策:

- trigram tokenizerを検証する。
- 日本語向けtokenizerの組み込みを検討する。
- タイトル検索では部分一致のfallbackを用意する。

### 10.5 サービス規約・ストア審査

原因:

- DOMから本文を抽出する行為がサービスやストアのポリシー上問題視される可能性がある。
- 拡張機能が会話本文を扱うため審査が厳しくなる可能性がある。

対策:

- 非公開APIを使わない。
- 自動大量取得を避ける。
- ユーザーが開いたページだけを対象にする。
- 権限とデータ利用を明確に説明する。
- 初期版はタイトル検索に限定して配布リスクを下げる。

## 11. 推奨マイルストーン

```text
Milestone 1:
  Rust CLIでChrome履歴からChatGPT会話タイトルだけを抽出できる

Milestone 2:
  Rust CLIでChrome / Edge / Brave / Arcの履歴を横断できる

Milestone 3:
  Rust CLIでSQLite保存とタイトル検索

Milestone 4:
  Tauri + TypeScriptでデスクトップ検索UI

Milestone 5:
  サービス別・ブラウザ別フィルタ

Milestone 6:
  本文取得用Chrome拡張のPoC

Milestone 7:
  Desktop Appと拡張機能の通信

Milestone 8:
  ChatGPT本文検索

Milestone 9:
  Claude / Gemini本文検索

Milestone 10:
  配布・署名・プライバシー説明整備
```

## 12. 最初に作るべき最小PoC

最初のPoCはデスクトップアプリではなく、CLIで十分。

目的:

- ブラウザ履歴から対象AIチャットのタイトルとURLが取れることを確認する。
- URLパターンとタイトルの実用性を検証する。
- 日本語タイトル検索がどの程度使えるか確認する。

PoC仕様:

```text
Command:
  ai-chat-history search "検索語"

Output:
  [ChatGPT] OAuth設計レビュー
  2026-05-14 10:00 / Chrome Default
  https://chatgpt.com/c/...

  [Claude] 採用面接の質問設計
  2026-05-10 21:30 / Arc Profile 1
  https://claude.ai/chat/...
```

このPoCで価値が確認できたら、TauriでUI化する。

## 13. 判断メモ

現時点の決定事項:

- 本体はデスクトップアプリにする。
- 技術スタックはTauri + TypeScript + Rust + SQLiteにする。
- 最初はTauri UIではなくRust CLIで履歴読み取りと検索の価値を検証する。
- Rustで作ったスキャン、DB、検索ロジックをTauriから再利用する。
- MVPはタイトル検索だけにする。
- ブラウザ履歴DBをローカルで読む。
- DBはSQLiteにする。
- 検索はSQLite FTS5から始める。
- 本文検索は拡張機能を追加して実装する。
- 本文はユーザーが開いた会話だけ保存する。
- 過去全会話の自動取得は避ける。
- 拡張機能は対象AIサービスのドメインだけに限定する。
- 本文保存はオプトインにする。

決定の背景:

- このアプリの主要リスクはUIではなく、ブラウザ履歴DBの安全な読み取り、SQLite/FTS、日本語検索、OS権限、拡張機能とのローカル通信にある。
- Rustはこれらのローカル処理を単体CLIとして検証しやすく、後でTauriのバックエンドとして再利用できる。
- TauriはOS標準WebViewとRustバックエンドを組み合わせるため、Electronより軽量なデスクトップアプリにしやすい。
- TypeScriptはTauriフロントエンドとブラウザ拡張機能の両方で使えるため、UIと拡張側の開発効率が高い。
- FlutterはUI面では有力だが、このプロジェクトではOS固有処理やNative Messagingとの接続が重要であり、Rust/Tauriの方が構成が単純になる。

## 14. 未決定事項

- 初期対応OSをmacOSに限定するか、最初からWindowsも含めるか。
- 初期対応ブラウザをChrome系に限定するか、Firefoxまで含めるか。
- Geminiの会話ID抽出をどこまで安定化できるか。
- 日本語検索にSQLite FTS5だけで十分か。
- 本文保存DBを暗号化するか。
- Native Messagingを初期から使うか、localhost通信で先にPoCするか。
- 拡張機能をストア配布するか、手動インストール前提にするか。
- セマンティック検索を将来入れるか。
- 添付ファイル名や画像説明を検索対象に含めるか。

## 15. 次のアクション

最初に実行するべき作業は以下。

1. Rust CLIプロジェクトを作る。
2. macOS上のChrome History DBから、ChatGPT / Claude / GeminiのURLとtitleを抽出する。
3. 同じ処理をEdge / Brave / Arcに広げる。
4. SQLiteに保存して `ai-chat-history search "検索語"` で検索できるようにする。
5. 実際の自分の履歴で、タイトル検索だけでどの程度有用か評価する。
6. 有用性が確認できたら、Rustロジックを再利用してTauri検索UIを作る。
7. その後、本文検索のPoCとしてChatGPTページだけを対象にしたTypeScript拡張機能を作る。

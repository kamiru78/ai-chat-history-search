# AIチャット横断検索デスクトップアプリ 開発計画

## 1. 目的

ChatGPT、Claude、Gemini の会話履歴を、サービス横断で検索できるデスクトップアプリを開発する。

初期版では、ブラウザ履歴に残る会話タイトルとURLを検索対象にする。その後は、公式エクスポートだけに依存せず、各サービスのWeb版、デスクトップアプリ、モバイルアプリ、Enterprise/Business系アカウントで取得可能な経路をcapture adapterとして分離し、取得できた範囲をローカルに保存・全文検索できるようにする。

重要な方針は次の通り。

- 手動エクスポートを前提にしない。
- 検索データは原則としてローカルに保存する。
- 初期MVPではデスクトップアプリ単体で成立させる。
- 公式エクスポート取り込みは、利用できるアカウントでは有効な補助導線として扱うが、唯一の本文取得手段にはしない。
- 継続的な本文取得は、後続フェーズでブラウザ拡張機能とログイン済みWeb UIのブラウザセッション内で明示実行するWeb Session Captureをcapture adapterとして追加して実現する。browser-traceはその取得経路を調査・検証するための解析工程として扱う。
- 過去の全会話を無制限に自動取得せず、ユーザーが明示的に対象サービス、対象アカウント、取得方式を選んだ範囲だけをインデックスする。
- ChatGPT / Claude / Gemini 以外のページにはアクセスしない設計にする。

## 2. 背景

ChatGPT、Claude、Gemini はそれぞれ独自の履歴検索機能を持つが、3サービスを横断して検索する標準機能はない。

また、各サービスのデータエクスポート機能を使えば会話本文を取得できる場合があるが、手動操作が必要であり、継続利用には向かない。さらに、Business/Enterprise系アカウントでは通常の個人向けエクスポートが使えない、または管理者・契約プラン・監査APIに依存するケースがある。

加えて、各サービスのデスクトップアプリやモバイルアプリで利用した履歴は、ブラウザ履歴DBに残らない。ブラウザ拡張機能だけでもネイティブアプリ内の会話本文は取得できないため、取得経路を「ブラウザ履歴」「公式エクスポート」「Web UI通信解析」「ブラウザセッション内でのユーザー開始型取得」「公式管理者API/監査エクスポート」「アプリローカルデータ調査」に分けて扱う必要がある。

一方、ブラウザ履歴には会話ページのタイトル、URL、最終訪問時刻が残る。タイトル検索だけであれば、ブラウザ履歴をローカルで読み取り、ChatGPT / Claude / Gemini の会話URLだけを抽出することで、比較的シンプルに横断検索を実現できる。

本文検索については、ブラウザ履歴には本文が含まれないため、取得方式ごとの制約を明示したうえで、取得できた本文だけをローカルDBに正規化して保存する必要がある。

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
- 公式エクスポートファイルをユーザー指定で取り込み、過去会話本文をローカルDBに保存する。
- 取得元をsource/capture methodとして保存し、後続の本文取得経路を追加できるDB/API境界にする。
- タイトルとURLを対象にキーワード検索できる。
- 検索結果から元の会話URLを開ける。
- 完全ローカルで動作する。
- クラウド同期や外部送信を行わない。

### 4.2 本文取得フェーズのスコープ

後続フェーズでは、取得方式をcapture adapterとして追加し、本文取得の対象を広げる。

- ChatGPT / Claude / Gemini の会話ページだけでcontent scriptを実行する。
- 表示中の会話本文を抽出する。
- browser-traceでログイン済みWeb UIのNetwork通信を観測し、履歴一覧・会話本文取得に使われるAPI候補、レスポンス形状、ページング、認証方式を解析する。
- 解析したAPI候補を、アプリ本体から直接呼べる公式/安定API、ブラウザセッション内でのみ利用する取得経路、利用しない非公開APIに分類する。
- 公式エクスポートが利用できるアカウントでは、過去会話本文の補完導線として取り込む。
- Business/Enterprise系アカウントでは、通常の個人向けエクスポートや管理者エクスポートを検索UXの主導線にしない。利用者本人がログイン済みWeb UIで確認できる履歴を、ブラウザセッション内で明示的に取り込む導線を優先する。
- デスクトップアプリやモバイルアプリ由来の履歴は、公式エクスポート、同期先Web UI、またはユーザーが明示的に提供するローカルデータの調査から扱える範囲を見極める。
- タイトル、URL、会話ID、本文、ロール、取得日時、取得元、取得状態をデスクトップアプリに送る。
- ローカルDBに本文を保存する。
- SQLite FTS5などで本文全文検索を行う。
- 本文取得済み、タイトルのみ、部分取得、取得失敗を区別して表示する。

### 4.3 非スコープ

初期段階では次をやらない。

- 手動エクスポートファイルだけを主方式にすること。
  - ただし、公式エクスポート取り込みは利用可能なアカウントの過去会話本文を補完する明示操作として扱う。
- ChatGPT / Claude / Gemini の非公開APIを、アプリ本体が資格情報を保存して直接叩くこと。
  - ただし、browser-traceでWeb UI通信を観測し、公式/非公式の判定、レスポンス形状、取得可能範囲を調査することはスコープに含める。
- ユーザーの明示開始・停止・対象指定なしに、ログイン済みブラウザをバックグラウンドで自動操作して大量取得すること。
- セッションCookie、認証トークン、パスワードなどの資格情報を収集・保存すること。
- 会話本文を外部サーバーに送信すること。
- セマンティック検索、ベクトル検索、LLM要約検索。
- チーム共有、マルチユーザー管理。
- 初期MVPでネイティブモバイルアプリ内部DBを直接読み取ること。

## 5. 基本方針

推奨アーキテクチャは次の通り。

```text
Phase 1:
  Desktop App only

Phase 2:
  Desktop App + Capture Adapters
    - Browser Extension
    - Official Export Import
    - Browser Trace Network Analysis
    - Web Session Capture
    - App-local Data Adapter (research)
```

デスクトップアプリを検索本体とし、本文取得はcapture adapterとして分離する。ブラウザ拡張機能はそのうちの1つであり、公式エクスポートやbrowser-trace Network解析だけでは覆えない継続取得を補完する。

理由は次の通り。

- デスクトップアプリなら複数ブラウザ、複数プロファイルを横断しやすい。
- ローカルDB、検索UI、暗号化、バックアップなどをアプリ側で一元管理できる。
- 拡張機能に過剰な履歴権限を与えずに済む。
- 本文取得は対象サイトに限定したcontent script、browser-traceで判明したブラウザセッション内限定の取得経路、公式エクスポート取り込みを使い分けられる。
- 将来、拡張機能なしのタイトル検索/公式エクスポート取り込みモード、拡張機能ありの継続的な本文取得モード、Enterprise向けのWeb Session Captureモードを併存できる。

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

### 6.8 LLMサービスアプリ / Enterprise Web Session取得経路

ブラウザ履歴と公式エクスポートだけでは、各サービスのデスクトップアプリ、モバイルアプリ、Business/Enterpriseアカウントの履歴を十分に扱えない。検索は思い出した時に即時に使える必要があるため、管理者エクスポートや監査APIのような非同期・権限依存の経路は主導線にしない。優先するのは、利用者本人がログイン済みWeb UIで閲覧できる履歴を、ブラウザセッション内で明示的にローカルへ取り込む経路である。

調査項目:

- ChatGPT / Claude / Gemini のWeb版、デスクトップアプリ、モバイルアプリで履歴が同期される範囲
- Business / Enterprise / Team / Workspaceアカウントで通常の個人向けデータエクスポートが使えるか
- ログイン済みWeb UIで、デスクトップ/モバイルアプリ由来の会話が履歴一覧・会話詳細として同期表示されるか
- Web UIセッション内で、履歴一覧と会話本文を読み取り専用で取得できるか
- ユーザーが開始・停止・対象範囲を指定できる取り込み導線にできるか
- 公式エクスポートで会話本文、添付ファイル名、プロジェクト/ワークスペース情報、分岐、共有リンクが含まれるか
- デスクトップアプリがローカルに保持するキャッシュや設定を、利用規約とユーザー同意の範囲で取り込めるか
- モバイルアプリ内部データを直接読むのではなく、同期済みWeb UIや公式エクスポートから補完できるか

### 6.9 Browser Trace Network API Analysis

browser-traceは、本番アプリの隠れたスクレイピング機能ではなく、Web UIが利用しているNetwork通信を観測し、履歴取得API候補を調査するための解析工程として扱う。目的は、公式エクスポートが使えないアカウントや、ブラウザ拡張だけでは初回の過去会話補完が弱いケースで、どの取得経路をWeb Session Captureとして安全に使えるかを見極めること。

調査項目:

- ChatGPT / Claude / Gemini のWeb UIが履歴一覧取得に使うAPI候補
- 会話本文取得API候補、リクエスト/レスポンス形状、ページング方式
- XHR / fetch / WebSocket / Server-Sent Events のどれで本文が流れるか
- Cookie、CSRF、Bearer token、署名付きヘッダーなど認証方式の分類
- API候補が公式/公開APIか、Web UI内部の非公開APIかの判定
- アプリ本体から直接呼べるか、ブラウザセッション内でのみ扱うべきか、利用しないべきかの判定
- セッションCookie、認証トークン、パスワードなどの資格情報を保存しない保証
- browser-traceのCDP Network出力を、サービス別API候補レポートに変換する開発フロー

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

### 本文取得対応後

```text
+-------------------------+          +------------------------+
| Capture Adapters        |          | Desktop App            |
|-------------------------|          |------------------------|
| Browser History Scan    |          | Capture Normalizer     |
| Official Export Import  |  ----->  | Local Receiver         |
| Browser Extension       |          | SQLite / FTS           |
| Browser Trace Analysis  |          | Search UI              |
| Admin Export Import     |          | Data Deletion / Policy |
| App-local Data Adapter  |          +------------------------+
+-------------------------+
         |
         v
+-------------------------+
| ChatGPT / Claude /      |
| Gemini web/apps/exports |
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
	    capture/
	      adapter.ts
	      normalizer.ts
	      browserHistoryAdapter.ts
	      officialExportAdapter.ts
	      browserTraceAdapter.ts
	      adminExportAdapter.ts
	      appLocalDataAdapter.ts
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
  capture_status TEXT NOT NULL DEFAULT 'title_only',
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

### capture_sources

取得方式を追加しても検索DBの中心モデルが揺れないように、取得元は別テーブルで管理する。

```sql
CREATE TABLE capture_sources (
  id TEXT PRIMARY KEY,
  source_type TEXT NOT NULL,
  service TEXT NOT NULL,
  account_label TEXT,
  workspace_label TEXT,
  permission_scope TEXT,
  last_captured_at TEXT,
  status TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
```

source_type例:

- `browser_history`
- `official_export`
- `browser_extension`
- `browser_trace`
- `web_session_capture`
- `admin_export`
- `app_local_data`

`conversations.capture_status` は `title_only` / `partial` / `complete` / `failed` を保持する。`messages` には将来的に `source_id` を持たせ、どの取得元から保存された本文かを追跡できるようにする。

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

本文抽出はcapture adapterごとに行い、共通の正規化層で `conversations` / `messages` に保存する。ブラウザ拡張機能のcontent scriptとWeb Session Captureは継続取得向け、browser-trace Network解析はWeb UIの履歴取得API候補の調査向け、公式エクスポートはファイル取り込み向けに分ける。

adapter共通の主な処理:

- 対象サイト上でのみ実行する。
- DOM、Web UIセッション内の読み取り専用レスポンス、公式エクスポートなど取得元ごとの形式からメッセージ単位で抽出する。
- user / assistant / system相当のroleを可能な範囲で判定する。
- document.title、location.href、会話ID、取得元、取得時刻を同時に送る。
- ブラウザ拡張機能ではMutationObserverで本文の更新を検知する。
- browser-trace Network解析ではCDPのNetworkイベントから履歴一覧・会話本文取得API候補を抽出し、公式/非公式、認証方式、ブラウザセッション内限定で扱うべきかを評価する。
- debounce、rate limit、件数上限で過剰送信や過剰アクセスを避ける。
- 同一会話の重複メッセージをアプリ側で統合する。
- 本文が未完全な可能性がある場合はcapture_statusをpartialにする。
- 取得方式の違いを検索結果に表示できるようにsource_typeを保持する。

送信データ例:

```json
{
  "service": "chatgpt",
  "url": "https://chatgpt.com/c/...",
  "title": "OAuth設計レビュー",
  "source_type": "browser_trace",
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

### 7.8.1 ChatGPT Enterprise Web Session Capture

ChatGPT Enterpriseでの主導線は、管理者エクスポートではなくWeb Session Captureにする。目的は、ユーザーが検索したいと思った時点でローカルDBを即時検索できる状態を作ることであり、手続き待ちや管理者依頼を前提にしない。

UX:

- 初回セットアップでは、ChatGPTを使っているブラウザに専用拡張機能またはブラウザ連携を入れる。
- ユーザーはChatGPT Webにログインした状態で、デスクトップアプリまたは拡張機能から `ChatGPTを更新` を押す。
- 取り込み対象は `現在開いている会話`、`最近更新された会話`、`期間指定`、`最大件数` から選べるようにする。
- 取り込み中は件数、進捗、停止ボタン、最後に取得した時刻を表示する。
- 取り込み後の検索はローカルSQLite/FTSで即時に行う。次回以降は差分更新だけにする。

取得方式:

- 対象ドメインは `https://chatgpt.com/*` と `https://chat.openai.com/*` に限定する。
- アプリ本体はCookie、Authorization header、セッショントークン、パスワードを保存しない。
- Web UI内部APIを使う場合でも、呼び出しはログイン済みブラウザセッション内に限定し、レスポンス本文を正規化した会話データだけをデスクトップアプリへ渡す。
- 生成、送信、削除、共有、設定変更など副作用のあるendpointは呼ばない。
- generation stream endpointは履歴取得候補にしない。
- サービス側変更で壊れる前提を置き、観測fixtureとcharacterization testでレスポンス変化を検知する。

データ連携:

- 初期実装では、既存の `browser_trace` JSON取り込み形式をWeb Session Captureの中間フォーマットとして再利用してよい。
- プロダクト機能としては `web_session_capture` source_typeを追加し、解析用の `browser_trace` とユーザー向けの継続取得を区別する。
- 取り込みは `CapturedConversation` / `CapturedMessage` に正規化し、既存の共通保存経路で `conversations` / `messages` / FTSへ反映する。
- `capture_status` は、本文を最後まで取得できた会話を `complete`、一部だけ取得できた会話を `partial`、タイトル/URLのみを `title_only`、取得失敗を `failed` とする。

最小実装スライス:

1. ChatGPTだけを対象に、現在開いている会話をDOMまたはセッション内レスポンスから1件取り込む。
2. `GET /backend-api/conversations` 相当で観測された履歴一覧を、ブラウザセッション内限定で最近N件だけ取得し、タイトル/URL/更新時刻を差分保存する。
3. 会話詳細取得を最近N件に限定して本文保存し、件数上限、停止、失敗会話の再試行を入れる。
4. ネイティブメッセージング、ローカル一時ファイル、またはTauri側の限定ローカル受け口のうち、最も安全でUXのよい連携方式を選ぶ。
5. ChatGPTで安定した後、Claude / Geminiは同じWeb Session Capture抽象に載せる。観測結果が不足するサービスはDOM captureから始める。

## 7.9 本文取得の限界

本文取得には、adapterごとに以下の制約がある。

- まだ開いていない過去会話の本文は取得できない。
- 画面に表示されていない古いメッセージはDOM上に存在しない可能性がある。
- 各サービスのDOM変更で抽出ロジックが壊れる可能性がある。
- 添付ファイル、画像、表、コードブロックの扱いは追加対応が必要。
- サービス側の仕様変更に継続対応が必要。
- 公式エクスポートは、アカウント種別や管理者ポリシーによって利用できない場合がある。
- Enterprise/Business系アカウントでは、通常の個人向けエクスポートが使えない場合がある。管理者承認や監査APIは検索UXの主導線にせず、Web Session Captureで利用者本人が閲覧できる範囲を優先する。
- デスクトップアプリやモバイルアプリ内だけで発生した履歴は、Web UIへ同期されない限りブラウザ履歴や拡張機能では取得できない。
- browser-traceで見つけた非公開APIは、アプリ本体が資格情報を保存して直接叩く方式にはしない。実装する場合は、ユーザーが開いているブラウザセッション内で明示実行する取得経路に限定する。

したがって、本文取得のプロダクト仕様は次のようにする。

```text
本文検索は「取得元ごとの制約の中で、ユーザーが明示的に許可した範囲」を対象とする。
検索結果には、title only / partial / complete / failed の取得状態を表示する。
```

公式エクスポート取り込みは、利用できるアカウントでの補助導線として扱う。管理者エクスポートや監査APIは、検索の即時性が必要な個人利用の主導線にはしない。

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
- browser-trace解析はユーザー操作で開始し、対象サービス、対象アカウント、解析対象runを明示する。
- Web Session Captureはユーザー操作で開始・停止し、対象サービス、対象アカウント、対象範囲、最大件数を明示する。
- 資格情報、Cookie、アクセストークン、パスワードを保存しない。
- Enterprise/Business系アカウントでは、利用者本人がWeb UIで閲覧できる範囲を主対象にする。管理者提供データは補助的なファイル取り込みとして扱い、検索UXの主導線にしない。

設定項目例:

```text
[ ] ChatGPTを対象にする
[ ] Claudeを対象にする
[ ] Geminiを対象にする

[ ] 本文を保存する
[ ] コードブロックを保存する
[ ] 添付ファイル名を保存する

[ ] Web Session Captureを有効にする
[ ] 取り込み最大件数を設定する
[ ] 期間指定で取り込む
[ ] 差分更新だけ行う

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

現在はTauri MVP デスクトップアプリを進行中。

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
- [x] 検索結果からURLを開くTauri commandとUIボタンを追加する。
- [x] サービス別・ブラウザ別フィルタをDB検索とUIに追加する。
- [x] インデックス状況を集計するcore API、Tauri command、UI表示を追加する。
- [x] 操作エラーを直近ログとして画面に表示する。
- [x] ローカルDB削除commandと確認付きUIを追加する。
- [x] 同一会話の複数ブラウザ訪問元をブラウザフィルタと状況表示に反映する。
- [x] 同じ会話の新しいタイトルへ追従しつつ、空タイトルでは既存タイトルを維持する。
- [x] DB最適化commandとUIを追加し、FTS最適化とVACUUMを実行できるようにする。
- [x] 保持期間設定を追加し、古い会話と訪問履歴を削除できるようにする。
- [x] 短い日本語語句で文字間に別文字が入るタイトルも検索できるfallbackを追加する。
- [x] 検索語のハイライト表示を追加する。
- [x] 検索欄へ移動するキーボード操作を追加する。
- [x] タスクトレイ常駐と表示/終了メニューを追加する。
- [x] Tauri global shortcut pluginを追加し、Cmd/Ctrl+Shift+Kでメインウィンドウを表示する。
- [x] macOS `.app` バンドルを生成できるようにする。
- [x] 公式エクスポート取り込みを高優先TODOに追加し、JSON/ZIP取り込みの初期実装を入れる。
- [x] 公式エクスポート由来の本文を `messages` テーブルとFTSに保存し、既存検索から見つけられるようにする。
- [x] `npm run build` でフロントエンドを検証する。
- [x] `cargo check -p ai-chat-history-desktop` でTauri command境界を検証する。

## 8.1 Phase 0: 調査・検証

Phase 0の未完了項目は、初期MVPの起動確認を止める blocker ではない。まずはmacOS + Chrome系ブラウザ + タイトル検索のMVPを優先し、Firefox / Safari / Windows / Linux はMVP動作確認後に広げる。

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
- [x] 検索結果からURLを開く処理を作る。
- [x] サービス別フィルタを作る。
- [x] ブラウザ別フィルタを作る。
- [x] インデックス再構築ボタンを作る。
- [x] インデックス状況画面を作る。
- [x] エラーログ表示を作る。
- [x] ローカルDB削除機能を作る。
- [x] READMEとセットアップ手順を書く。

## 8.3.1 Phase 2.5: 公式エクスポート取り込み

優先度高。ただし、公式エクスポートはアカウント種別や管理者ポリシーで利用できない場合があるため、唯一の本文取得方式にはしない。ブラウザ履歴スキャンと併用し、デスクトップアプリ単体で過去会話本文を補完するための明示的な取り込み導線として扱う。

- [x] 公式エクスポート取り込みを高優先TODOとして明示する。
- [x] `messages` テーブルと `messages_fts` を追加する。
- [x] 公式エクスポート由来の本文を `conversations.has_body` に反映する。
- [x] 本文FTS検索と日本語LIKE fallbackを既存検索に統合する。
- [x] ChatGPT `conversations.json` 形式を取り込む。
- [x] ChatGPT / Claude / Gemini のJSONを含むzipを走査できるようにする。
- [x] Claudeの会話JSON形式を取り込む。
- [x] Gemini Apps Activity / Google Takeout由来のJSONとHTMLを暫定取り込みする。
- [x] Tauri commandから公式エクスポートファイルを取り込めるようにする。
- [x] UIに公式エクスポートファイルパス入力と取り込みボタンを追加する。
- [x] 実際のChatGPT公式エクスポートzipで `chat.html` / `conversations.json` の同梱状況と形式差分を確認する。
- [x] 実際のClaude公式エクスポートzipで形式差分を確認する。
- [x] 実際のGemini / Google Takeoutエクスポートで会話単位に復元できる範囲を確認する。
- [x] ファイル選択ダイアログを追加し、パス手入力を不要にする。
- [x] 取り込み前の件数プレビューを追加する。
- [x] 公式エクスポート取り込み時の差分更新表示を追加する。
- [x] 取り込み済み本文だけを削除する導線を追加する。

実エクスポート確認結果（2026-05-17）:

- `/Users/a13681/Downloads/openai.zip`: `chat.html`, `conversations.json`, `library_files.json`, `user.json`, `user_settings.json`, `export_manifest.json`, 添付ファイルを確認。現行parserは `conversations.json` を処理し、preview結果は `files=1`, `conversations=4`, `messages=15`。
- `/Users/a13681/Downloads/claude.zip`: `users.json`, `projects/*.json`, `memories.json`, `conversations.json` を確認。`conversations.json` は配列で、各会話が `uuid`, `name`, `created_at`, `updated_at`, `chat_messages` を持つ。preview結果は `files=1`, `conversations=336`, `messages=1336`。
- `/Users/a13681/Downloads/gemini.zip`: Google Takeout形式で、主データは `Takeout/.../Gemini .../*.html`。JSON会話ファイルではなく、`outer-cell` HTML block が985件あり、添付画像/音声/CSVなども同梱される。HTML blockから本文検索用テキストを抽出する暫定parserを追加し、preview結果は `files=1`, `conversations=985`, `messages=985`。
- Gemini Takeout HTMLには明確なユーザー/assistantロール分離や会話単位のmessage配列がないため、初期実装では1 activity blockを1 conversation / 1 searchable messageとして保存する。添付ファイル名や音声transcriptの個別復元は後続課題。

## 8.3.2 Phase 2.6: Capture Adapter基盤

公式エクスポート非対応アカウント、Enterprise/Business系アカウント、ブラウザ履歴に残らない各サービスアプリ由来の履歴を扱うため、本文取得経路をadapter化する。

- [x] `CaptureAdapter` の共通入力/出力モデルを定義する。
- [x] `browser_history` / `official_export` / `browser_extension` / `browser_trace` / `admin_export` / `app_local_data` のsource_typeをDBとUIに反映する。
- [x] `capture_sources` 相当の取得元管理を追加する。
- [x] 取得状態を `title_only` / `partial` / `complete` / `failed` で表示できるようにする。
- [x] browser-trace由来の正規化JSONファイルを共通Capture保存経路に取り込めるようにする。
- [x] browser-traceのCDP Network出力から、ChatGPT / Claude / Geminiの履歴取得API候補を抽出する解析PoCを作る。
- [x] API候補ごとに、認証ヘッダー種別、ページング手掛かり、transport、API family、直接呼び出しリスクを値なしで表示する。
- [x] 解析したAPI候補を、ブラウザセッション内限定、要調査、直接利用しない、に機械分類する。
- [x] Network解析結果をサービス別に集約し、履歴一覧/本文/stream/利用方針の観測サマリとして表示する。
- [x] 実観測ログからサービス別の代表endpoint、認証方式、ページング手掛かり、未観測項目を観測メモとして生成する。
- [x] 観測メモをMarkdownとして生成し、調査ログや計画メモに転記しやすくする。
- [x] 観測メモMarkdownをデスクトップUIからコピーできるようにする。
- [x] browser-traceで実際のChatGPT / Claude / Gemini Web UI操作を観測し、履歴一覧API、会話本文API、ページング、認証方式をサービス別に記録する。
- [x] 実観測結果をもとに、公式/安定APIとして扱える候補があるか確認する。
- [x] 直接API adapterを実装する場合の認証方式を決める。今回観測したWeb UI内部APIは直接API adapter化せず、アプリ本体がCookie/トークンを保存する方式は採用しない。
- [x] Enterprise/Business系アカウント向けに、公式管理者API/監査エクスポート/管理者提供ファイルの取り込み可能性を調査する。
- [x] デスクトップアプリやモバイルアプリ由来の履歴がWeb UIまたは公式エクスポートに同期される範囲を調査する。

### 新セッション引き継ぎ: browser-trace実観測

現在の状態:

- `browser-trace` skill は `/Users/a13681/.codex/skills/browser-trace` にインストール済み。
- 動作前提は確認済み。Node は `v20.19.4`、`browse` は `0.6.0`、`browse cdp` と `jq` は利用可能。
- 新しいCodexセッションで skill として認識させるには、Codex を再起動する。
- アプリ側には `Network Trace` 解析導線があり、browser-trace の `.o11y/<run-id>` ディレクトリを指定すると、サービス別の候補、代表endpoint、認証/ページング手掛かり、観測メモMarkdownを表示できる。
- 観測メモMarkdownはUIの `コピー` ボタンで取得できる。

ユーザーが次にやること:

1. Codex を再起動する。再起動後に `browser-trace` skill が使える状態になる。
2. ログイン用の隔離Chromeを起動する。

   ```bash
   "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
     --remote-debugging-port=9222 \
     --user-data-dir=/tmp/ai-chat-history-o11y \
     about:blank
   ```

3. 起動したChromeで ChatGPT / Claude / Gemini に手動ログインする。
4. 別ターミナルで `browser-trace` skill ディレクトリに移動し、captureを開始する。

   ```bash
   cd /Users/a13681/.codex/skills/browser-trace
   node scripts/start-capture.mjs 9222 llm-history-observation
   ```

5. 同じChromeで、各サービスごとに以下を最低1回ずつ実行する。

   - 履歴一覧を開く。
   - 既存会話を1つ開く。
   - 履歴の追加読み込み、ページング、スクロールロードがあれば実行する。
   - 新規メッセージ送信など、生成streamが出る操作を1回実行する。

6. captureを停止し、CDPログを分割する。

   ```bash
   node scripts/stop-capture.mjs llm-history-observation
   node scripts/bisect-cdp.mjs llm-history-observation
   ```

7. デスクトップアプリの `Network Trace` に `/Users/a13681/.codex/skills/browser-trace/.o11y/llm-history-observation` を指定して `解析` を押す。
8. 表示された `観測メモMarkdown` を `コピー` し、この計画メモの実観測結果欄として貼る。

次のCodexがやること:

- ユーザーが貼った観測メモMarkdownをもとに、ChatGPT / Claude / Gemini ごとに、履歴一覧API候補、会話本文API候補、ページング方式、認証方式、生成stream endpointを整理する。
- 公式/安定APIとして扱える候補があるかを確認する。判断できないものは `ブラウザセッション内限定` または `要調査` に留める。
- `do_not_call_directly` に分類された生成stream endpointを、履歴取得adapterの直接呼び出し候補にしない。
- アプリ本体がCookieやセッショントークンを保存する直接API adapterには、観測結果と安全性判断が揃うまで進まない。
- 必要なら `crates/ai-chat-history-core/src/browser_trace_network.rs` の分類ルールを、実観測結果に合わせて characterization test 付きで調整する。

実観測結果貼り付け欄:

```md
# Browser Trace Network Observation

- files_analyzed: 74
- requests_analyzed: 5826
- policy_buckets: browser_session_only=119, investigate_before_use=299, do_not_call_directly=20

## ChatGPT

- candidates: total=132, history_list=17, conversation_detail=7, generation_stream=3
- policies: browser_session_only=119, investigate_before_use=10, do_not_call_directly=3
- auth: authorization_header, token_header, service_session_header
- pagination: offset:offset, limit:limit, cursor:cursor
- notes: generation_or_streaming_endpoint_present
- history_list: GET `https://chatgpt.com/backend-api/conversations?offset&limit&order&is_archived&is_starred` (transport=fetch, api_family=rest, policy=browser_session_only, risk=session_bound_auth, status=200, mime=application/json, pagination=offset:offset, limit:limit, request_shape=none)
- conversation_detail: POST `https://chatgpt.com/backend-api/conversation/init` (transport=fetch, api_family=rest, policy=browser_session_only, risk=session_bound_auth, status=200, mime=application/json, pagination=none, request_shape=none)
- generation_stream: GET `https://chatgpt.com/backend-api/conversation/{id}/stream_status` (transport=fetch, api_family=rest, policy=do_not_call_directly, risk=session_bound_auth, status=200, mime=application/json, pagination=none, request_shape=none)

## Claude

- candidates: total=282, history_list=13, conversation_detail=5, generation_stream=16
- policies: browser_session_only=0, investigate_before_use=266, do_not_call_directly=16
- auth: none
- pagination: limit:limit, offset:offset
- notes: generation_or_streaming_endpoint_present, auth_not_observed
- history_list: GET `https://claude.ai/api/organizations/{id}/{id}?limit&offset&consistency` (transport=fetch, api_family=rest, policy=investigate_before_use, risk=unknown_no_auth_seen, status=200, mime=application/json, pagination=limit:limit, offset:offset, request_shape=none)
- conversation_detail: POST `https://claude.ai/api/organizations/{id}/chat_conversations/{id}/title` (transport=fetch, api_family=rest, policy=investigate_before_use, risk=unknown_no_auth_seen, status=200, mime=application/json, pagination=none, request_shape=json_body)
- generation_stream: POST `https://claude.ai/api/organizations/{id}/chat_conversations/{id}/completion` (transport=sse, api_family=streaming_http, policy=do_not_call_directly, risk=unknown_no_auth_seen, status=200, mime=text/event-stream, pagination=none, request_shape=graphql_body)

## Gemini

- candidates: total=24, history_list=0, conversation_detail=0, generation_stream=1
- policies: browser_session_only=0, investigate_before_use=23, do_not_call_directly=1
- auth: none
- pagination: none
- notes: history_list_not_observed, conversation_detail_not_observed, generation_or_streaming_endpoint_present, auth_not_observed
- history_list: not_observed
- conversation_detail: not_observed
- generation_stream: POST `https://gemini.google.com/_/BardChatUi/data/assistant.lamda.BardFrontendService/StreamGenerate?bl&f.sid&hl&_reqid&rt` (transport=xhr, api_family=rest, policy=do_not_call_directly, risk=unknown_no_auth_seen, status=200, mime=application/json, pagination=none, request_shape=form_body)
```

実観測後の整理:

- ChatGPT: 履歴一覧は `backend-api/conversations` で `offset` / `limit` / `cursor` 系のページング手掛かりが観測された。認証は `authorization_header` / `token_header` / `service_session_header` を含み、代表候補は `browser_session_only`。アプリ本体からCookieやトークンを保存して直接呼ぶ候補にはしない。
- Claude: 履歴一覧らしきAPI、会話タイトル系API、completion streamは観測されたが、authがCDPログ上では観測されていない。代表候補は `investigate_before_use` のままにし、公式/安定API扱いにはしない。
- Gemini: 生成streamは観測されたが、履歴一覧と会話本文取得は未観測。今回のログだけでは本文取得adapter候補を判断できない。
- 生成stream endpointは全サービスで `do_not_call_directly` を維持し、履歴取得adapterの直接呼び出し候補から除外する。
- 今回の実観測では、アプリ本体から直接呼べる公式/安定APIとして扱える候補は確認できなかった。当面はChatGPTのWeb Session Capture、ブラウザ拡張/DOM capture、利用可能な場合の公式エクスポート取り込みを優先する。管理者提供データ取り込みは検索UXの主導線にしない。

追加観測結果:

- run directory: `/Users/a13681/.codex/skills/browser-trace/.o11y/llm-history-deep-20260517`
- 操作: ログイン済みChromeをCDPで操作し、ChatGPT / Claude / Gemini それぞれで履歴表示、既存会話表示、履歴リストスクロールを実行した。新規メッセージ送信は副作用を避けるため未実施。
- ChatGPT: 会話本文取得候補として `GET https://chatgpt.com/backend-api/conversation/{conversation_id}` を観測した。前回代表候補だった `POST /backend-api/conversation/init` は会話表示時の補助APIであり、本文取得の第一候補ではない。履歴一覧は `GET /backend-api/conversations?offset=0&limit=28&order=updated&is_archived=false&is_starred=false`、プロジェクト/GPT別履歴は `GET /backend-api/gizmos/{gizmo_id}/conversations?cursor=0`。認証は `Authorization`、`OAI-Session-Id`、`OAI-Device-Id` などのセッション依存ヘッダーを伴うため、直接API adapter候補にはしない。
- Claude: 会話本文取得候補として `GET https://claude.ai/api/organizations/{organization_id}/chat_conversations/{conversation_id}?tree=True&rendering_mode=messages&render_all_tools=true&consistency=strong` を観測した。履歴一覧は `GET /api/organizations/{organization_id}/chat_conversations_v2?limit=30&offset=0&consistency=eventual`、追加読み込みで `offset=30` / `offset=60` を観測した。前回の `POST /title` は本文取得候補から外す。Cookieベース認証が明示ヘッダーに出ていないだけの可能性が高く、`investigate_before_use` のままにする。
- Gemini: 既存会話表示で `POST https://gemini.google.com/_/BardChatUi/data/batchexecute?rpcids=hNvQHb&source-path=/app/{conversation_id}` を観測した。`f.req` には `c_{conversation_id}` が含まれるため、会話本文取得候補として扱える可能性がある。履歴スクロールでは `rpcids=MaZiqc` を観測し、`f.req` に件数らしき `20` とページングトークンらしき長い文字列が含まれる。Geminiは単一REST endpointではなく `batchexecute` + RPC ID + form body の解析が必要。
- 追加観測により、Web UI内部APIの解析可能性は上がった。ただし3サービスとも公式/安定APIとは言えず、アプリ本体が認証情報を保存して直接呼ぶ設計には進めない。実装するなら、ログイン済みブラウザセッション内でユーザー操作に追従して取得するcapture adapter、またはブラウザ拡張/DOM captureを優先する。

Enterprise/Business / アプリ同期調査結果（2026-05-17）:

- ChatGPT:
  - 個人向けデータエクスポートは会話履歴を含むが、OpenAI HelpではChatGPT Business / Enterpriseアカウントのチャットエクスポートは利用不可とされている。Business / Enterprise系は個人ユーザーの通常エクスポートに依存しない。
  - 管理対象アカウントでは、組織設定と適用法令の範囲で管理者が会話履歴、共有ワークスペースコンテンツ、利用/活動メタデータを access / export / audit / retain / delete できる可能性がある。
  - Enterprise / Edu向けにはCompliance Platform / Compliance APIがあり、workspaceの監査・コンプライアンス用ログ/メタデータをeDiscovery、DLP、SIEMへ接続できる。Logs Platformの保持は30日なので、使う場合は継続ダウンロードまたは管理者提供ファイル取り込みを前提にする。
  - macOSアプリの会話/ファイルはWeb版と同じデータ保持ポリシーに従い、macOSアプリでアップロードしたファイルはローカルではなくクラウド上でOpenAIアカウントに紐づく。AndroidアプリにもData Controlsから全履歴/データのエクスポート導線がある。Temporary Chatは履歴に表示されないため取り込み対象外。
- Claude:
  - 個人ユーザーはWeb appまたはClaude DesktopのSettings > Privacyから会話データを含むエクスポートを取得できる。Claude for iOS / Androidからのエクスポート実行は不可。
  - Team / EnterpriseのPrimary OwnerはWeb appまたはClaude DesktopのOrganization settings > Data and Privacyから組織データをエクスポートできる。削除済みメッセージ/ファイル/プロジェクトは、削除後に開始したエクスポートには含まれない。
  - Enterpriseのaudit logsは過去180日分をエクスポートできるが、チャットやプロジェクトのタイトル/本文はaudit logsには含まれず、識別子のみ。本文はPrimary Ownerのdata exports、またはEnterprise向けCompliance APIのchat data / file content取得を検討する。
  - Claude mobileのvoice modeは音声会話のテキスト transcript が通常のテキスト会話と同様にchat historyへ保存される。モバイル単体のローカルDBを読むのではなく、アカウント履歴/エクスポート経由で扱う。
- Gemini:
  - Google WorkspaceではVaultでGemini app conversationsを検索し、検索結果をエクスポートできる。Vault exportには会話所有者ごとのXMLが含まれ、Email、ConversationId、ConversationTopic、prompt/response、model version、timestampなどを取得できる。
  - Google Workspace Data Export toolはGemini data / Google Workspace with Gemini dataを組織エクスポート対象に含む。super administrator権限、2SV、Google Cloud有効化、Cloud Storage archiveが前提。
  - Google WorkspaceのGemini web / mobile appは会話履歴が既定で18か月保存され、管理者が3/18/36か月または履歴オフに変更できる。Keep Activityがオンの場合、Gemini web / mobile apps由来のactivityが含まれる。
  - 個人アカウントではGemini Apps Activityに保存され、Gemini Liveのtranscriptや関連音声/画面共有データもKeep Activityがオンならactivityに保存される。通常のWeb UI内部APIではなく、Google Takeout / Workspace Data Export / Vault exportのファイル取り込みを優先する。
- 取り込み方針:
  - `admin_export` adapterは設計上の拡張余地として残すが、個人が思いついた瞬間に検索するUXの主導線にはしない。
  - 監査ログは利用状況・識別子・時系列の補助データであり、本文検索の即時性を満たさない。
  - デスクトップ/モバイルアプリ由来の履歴は、各サービスのWeb UIへ同期されて利用者本人が閲覧できる範囲をWeb Session Captureで対象にする。ローカルアプリ内部DBやモバイル端末内部データを直接読むadapterは作らない。
  - 次の実装候補は、ChatGPT Enterprise向けの `web_session_capture` adapter。管理者提供ZIP/JSON/XML/CSVのpreview adapterは、実サンプルと明確な利用者ニーズが出るまで後回しにする。

参照した公式情報:

- OpenAI Help: [ChatGPT data export](https://help.openai.com/en/articles/7260999-how-do-i-export-my-chatgpt-history-and-data), [managed ChatGPT account access](https://help.openai.com/en/articles/20001067), [Compliance Platform](https://help.openai.com/en/articles/9261474-compliance-api-for-chatgpt-enterprise-edu-and-chatgpt-for-teachers), [macOS app retention](https://help.openai.com/en/articles/9268871-how-is-data-retained-in-the-macos-app), [Android app export](https://help.openai.com/en/articles/8167885-how-to-export-your-data-from-the-chatgpt-android-app), [Temporary Chat](https://help.openai.com/en/articles/9295248).
- Claude Help Center: [individual export](https://support.claude.com/en/articles/9450526-how-can-i-export-my-claude-data), [organization data export](https://support.claude.com/en/articles/13346720-export-your-organization-s-data), [audit logs](https://support.claude.com/en/articles/9970975-access-audit-logs), [Compliance API](https://support.claude.com/en/articles/13015708-access-the-compliance-api), [voice mode](https://support.claude.com/en/articles/11101966-using-voice-mode).
- Google Help: [Vault Gemini app search/export](https://support.google.com/vault/answer/15695746), [Vault export contents](https://support.google.com/vault/answer/6099459), [Workspace Data Export tool](https://support.google.com/a/answer/14339894), [Gemini activity settings](https://support.google.com/a/answer/14571493), [personal Gemini Apps Activity](https://support.google.com/gemini/answer/13278892).

## 8.3.3 Phase 2.7: ChatGPT Enterprise Web Session Capture

優先度最上位。ChatGPT Enterpriseをアプリ中心で使う場合、公式エクスポートや管理者エクスポートは検索したい瞬間に間に合わないため、ログイン済みWeb UIのブラウザセッション内で明示的に取り込む導線を先に作る。

- [x] `web_session_capture` をsource_typeに追加し、`browser_trace` 解析データとユーザー向け継続取得を区別する。
- [x] 既存の `browser_trace` JSON取り込み形式を、Web Session Captureの中間フォーマットとして再利用できるか確認する。
- [x] ChatGPTの現在開いている会話を1件だけ取り込むcharacterization testと最小adapterを作る。
- [x] ChatGPTの履歴一覧fixtureを使い、最近N件のタイトル/URL/更新時刻を差分保存するテストを作る。
- [x] ChatGPTの会話詳細fixtureを使い、本文を `CapturedConversation` / `CapturedMessage` に正規化するテストを作る。
- [x] ブラウザ連携方式を、Native Messaging、ローカル一時ファイル、Tauri側の限定ローカル受け口から選ぶ。選定時は資格情報を渡さないこと、CSRF/ローカルポート悪用を防ぐこと、ユーザー操作なしに起動しないことを条件にする。
- [x] Native Messaging前の最小PoCとして、現在開いているChatGPT会話を `web_session_capture` JSONでダウンロードするChrome拡張を作る。
- [x] Native Messaging hostのstdio受信口をデスクトップバイナリに追加し、拡張payloadを直接 `web_session_capture` として取り込めるようにする。
- [x] Chrome用Native Messaging host manifest登録をCLI/デスクトップUIから実行できるようにする。
- [x] デスクトップUIに `ChatGPTを更新`、対象範囲、最大件数、停止、最終取得時刻、失敗件数を表示する。
- [x] Native Messaging hostの登録状態を読み戻し、host pathや拡張ID許可のずれをUIで確認できるようにする。
- [x] 取り込み状態を `capture_sources` に保存し、次回以降は差分更新を基本にする。
- [x] generation stream、送信、削除、共有、設定変更など副作用のあるendpointを明示的に除外するテストを追加する。

実装メモ:

- `web_session_capture` source_typeはcore enum、Tauri command、desktop UI表示に追加済み。
- Web Session Capture JSONは、`browser_trace` JSONと同じ `{ conversations: [...] }` / 配列 / 単一conversation形状を使い、取り込み入口で `web_session_capture` として保存する。
- `source_type` がJSON内にある場合、取り込み入口と一致しない値は拒否する。解析用 `browser_trace` とプロダクト用 `web_session_capture` の混入を避けるため。
- ChatGPT会話詳細レスポンスの `mapping` から1会話分の本文を `CapturedConversation` / `CapturedMessage` に正規化する最小adapterとcharacterization testを追加済み。通信・ブラウザ連携はまだ未実装。
- ChatGPT履歴一覧レスポンスの `items` から最近N件のtitle/URL/update_timeを `title_only` 会話として正規化し、共通保存経路で差分更新できることをテストで固定済み。
- ブラウザ連携方式は、開発中の最小PoCではローカル一時JSONファイルを使い、プロダクトの `ChatGPTを更新` ではNative Messagingを採用する。Tauri側のlocalhost受け口はCSRF/ローカルポート悪用対策が重くなるため初期採用しない。
- `browser-extension/` にManifest V3の最小Chrome拡張を追加済み。拡張ボタン押下時だけ現在のChatGPT会話DOMを読み、Native Messaging hostが未登録なら `web-session-capture-*.json` をダウンロードする。対象hostは `chatgpt.com` / `chat.openai.com` のみで、`history` / `<all_urls>` 権限は使わない。
- 拡張側はNative Messaging送信を試し、失敗時だけJSONダウンロードへフォールバックする構造に変更済み。
- デスクトップバイナリは `--native-messaging-host` 起動時、またはChromeが渡す `chrome-extension://.../` origin引数付き起動時に、Chrome Native Messagingのlength-prefixed JSONをstdin/stdoutで処理し、`import_web_session_capture` payloadをローカルSQLiteへ直接取り込む。
- Chrome拡張には固定public keyを入れ、unpacked extension IDを `bkhaamaobenpdacdahbpgeoogkdpeilc` に安定化した。Chrome用host manifestは、CLIの `--install-chrome-native-messaging-host` またはデスクトップUIの `Native登録` から登録できる。現時点ではChrome向けのみで、Edge/Brave/ArcやWindows registry登録は後続対応。
- デスクトップUIはChrome Native Messaging host manifestを読み戻し、未登録、古いhost path、拡張ID未許可などを `確認` ボタンと起動時metadata更新で表示する。
- デスクトップUIの `ChatGPTを更新` は、Native host登録を確認したうえでChatGPT Webを開く。現時点の実取り込み開始は拡張ボタン押下で行い、UIは対象範囲、最大件数、停止、最終取得時刻、失敗件数を表示する。最近N件の自動巡回と停止制御は後続実装。
- Network解析の分類器では、generation streamに加えて送信、削除、共有、設定変更などの副作用endpointを `side_effect` / `do_not_call_directly` として分類し、履歴一覧・会話本文候補から除外するテストを追加済み。

## 8.4 Phase 3: 品質改善

- [x] 重複会話の統合ロジックを改善する。
- [x] 同じ会話のタイトル変更に追従する。
- [ ] 長文会話の検索性能を測定する。本文保存実装後に実施する。
- [x] DBサイズ肥大化への対策を入れる。
- [x] retention設定を作る。
- [x] 日本語検索品質を改善する。
- [x] 検索ハイライトを実装する。
- [x] キーボード操作を改善する。
- [x] グローバルショートカットを実装する。
- [x] メニューバー/タスクトレイ常駐を実装する。

## 8.5 Phase 4: 配布・運用

- [x] macOSビルドを作る。
- [ ] Windowsビルドを作る。
- [ ] Linuxビルドを作る。
- [ ] macOS notarizationを設定する。
- [ ] Windows code signingを設定する。
- [ ] 自動アップデート方式を決める。
- [ ] クラッシュログの扱いを決める。
- [ ] プライバシーポリシーを書く。
- [ ] オンボーディングを作る。
- [ ] 初回スキャン前の説明画面を作る。
- [ ] ユーザーが全データを削除できる導線を作る。

macOSビルド手順:

```sh
cd apps/desktop
npm run tauri:build
```

- `tauri.conf.json` の `bundle.targets` は `["app"]` なので、macOSでは `.app` バンドルを生成する。
- 生成物は workspace root の `target/release/bundle/macos/AI Chat History Search.app` に出る。
- notarization / code signing / DMG化は別タスク。現時点のローカル検証用ビルドでは未設定。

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
- [ ] 公式エクスポートファイルを取り込み、本文検索できる。

## 9.2 本文検索版

本文検索版の完了条件:

- [ ] 公式エクスポート由来の本文を検索できる。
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
- Web UI内部APIを直接呼ぶ実装が、ユーザー同意のない自動スクレイピングや規約違反に見える可能性がある。
- Enterprise/Business系アカウントでは、個人ユーザーの同意だけでは取得権限が不十分な場合がある。

対策:

- 非公開APIをアプリ本体から資格情報付きで直接呼ぶ実装は避ける。browser-traceで見つけたAPIは、公式/非公式、認証方式、許可可能性を判定してから扱う。
- ユーザーの明示開始・停止・対象指定のない自動大量取得を避ける。
- ユーザーが開いたページ、ユーザーがログイン済みWeb UIで閲覧できる履歴、またはユーザーが提供したファイルだけを主対象にする。
- browser-traceを使う調査はheadless/background大量取得にせず、ユーザーが明示した対象サービスとrunだけを解析する。
- 資格情報、Cookie、アクセストークン、パスワードを保存しない。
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
  検索結果からURLを開く処理、インデックス状況、データ削除

Milestone 7:
  検索品質、キーボード操作、メニューバー/タスクトレイ常駐

Milestone 8:
  Capture Adapter基盤、browser-trace Network解析PoC、ChatGPT Enterprise Web Session Capture

Milestone 9:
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
- MVPのブラウザ履歴スキャンはタイトル検索を基本にする。
- ブラウザ履歴DBをローカルで読む。
- 公式エクスポート取り込みは高優先の補助導線として実装するが、唯一の本文取得方式にはしない。
- 本文取得はcapture adapterとして分離し、ブラウザ拡張機能、browser-trace Network解析で判明したWeb Session Capture経路、公式エクスポート取り込みを追加できる構成にする。
- DBはSQLiteにする。
- 検索はSQLite FTS5から始める。
- 継続的な本文取得は拡張機能またはWeb Session Captureを追加して実装する。
- ChatGPT Enterpriseの過去会話補完は、ログイン済みWeb UIのブラウザセッション内でユーザーが明示実行する取得経路を主導線にする。公式エクスポートは利用可能な場合だけ補助導線にする。
- 本文はユーザーが明示的に許可した範囲だけ保存する。
- ユーザー同意なしのバックグラウンド大量取得は避ける。
- 拡張機能は対象AIサービスのドメインだけに限定する。
- 本文保存はオプトインにする。

決定の背景:

- このアプリの主要リスクはUIではなく、ブラウザ履歴DBの安全な読み取り、SQLite/FTS、日本語検索、OS権限、拡張機能とのローカル通信、取得経路ごとの権限・規約・Enterprise制約にある。
- Rustはこれらのローカル処理を単体CLIとして検証しやすく、後でTauriのバックエンドとして再利用できる。
- TauriはOS標準WebViewとRustバックエンドを組み合わせるため、Electronより軽量なデスクトップアプリにしやすい。
- TypeScriptはTauriフロントエンドとブラウザ拡張機能の両方で使えるため、UIと拡張側の開発効率が高い。
- FlutterはUI面では有力だが、このプロジェクトではOS固有処理やNative Messagingとの接続が重要であり、Rust/Tauriの方が構成が単純になる。

## 14. 未決定事項

- 初期対応OSをmacOSに限定するか、最初からWindowsも含めるか。
- 初期対応ブラウザをChrome系に限定するか、Firefoxまで含めるか。
- Geminiの会話ID抽出をどこまで安定化できるか。
- 日本語検索にSQLite FTS5だけで十分か。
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
7. Tauri実アプリ上でscan/searchを確認し、URLを開く処理とフィルタを追加する。

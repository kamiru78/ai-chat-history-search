## リポジトリ構成
- このリポジトリは Rust workspace で、ルートの `Cargo.toml` が以下の member を束ねる。
  - `crates/ai-chat-history-core`: ブラウザ履歴スキャン、AIチャットURL分類、SQLite/FTS保存、検索ロジックの中核。
  - `crates/ai-chat-history-cli`: `scan` / `search` を実行する検証用CLI。core crate を利用する薄い入口。
  - `apps/desktop/src-tauri`: Tauri 2 のRustバックエンド。core crate を呼び出す Tauri command とURLを開く処理を持つ。
- `apps/desktop` は Tauri + React + Vite のデスクトップアプリ本体。
  - `apps/desktop/src/main.tsx`: React UI の入口。
  - `apps/desktop/src/styles.css`: デスクトップUIのスタイル。
  - `apps/desktop/src-tauri/src/main.rs`: Tauri command とアプリ起動処理。
  - `apps/desktop/package.json`: Vite/Tauri の npm scripts とフロントエンド依存。
- `ai-chat-history-desktop-app-plan.md` はデスクトップアプリ化の計画メモ。実装判断の背景確認に使う。
- `.ai-chat-history/`, `target/`, `apps/desktop/node_modules/`, `apps/desktop/dist/` はローカル状態または生成物で、通常は編集・レビュー対象から外す。

## 基本ルール
- 不具合対応では、まず原因・影響範囲・守るべき仕様/不変条件を整理し、安易な局所修正を行わないこと
- 修正前に、原則として不具合を再現するテストまたは既存仕様を固定する characterization test を追加すること
  - ただし、先に責務分離や pure helper 化を行わないと安全にテストできない場合は、最小限のリファクタリング計画を立ててからテストを追加すること
  - テストは実装詳細ではなく、ユーザーに見える挙動・データ整合性・状態遷移の不変条件を優先して固定すること
- コード修正後は、追加/変更したテストだけでなく、同じ責務に関係する周辺テストも実行すること
- コード修正後は、該当箇所のアーキテクチャに違反していないか、実装の責務が適切かセルフチェックすること
- 調査、コード修正が完了したら最後に全体を俯瞰し、不整合や違和感がないかセルフレビューし、不整合や違和感がなくなるまで修正とレビューを繰り返すこと
- コードを修正したらコミットメッセージ用に修正の要約（日本語）を返答すること

# AGENTS.md — shikiban

## 1. プロジェクト概要と参照ドキュメント

このリポジトリは **shikiban**（プリセット: `rust-cli`）である。実装・変更前に必ず以下のドキュメントを読み込むこと。

* `docs/design/01_project_overview.md`: 目的・全体ワークフロー・MVPスコープ・非機能要件
* `docs/design/02_data_modeling.md`: ドメイン用語・データ構造（ファイル / DB）・バリデーション・状態遷移・終了コード
* `docs/design/03_architecture.md`: アーキテクチャ・ディレクトリ構成・セキュリティ境界・テスト戦略・設計判断メモ
* `docs/specs/`: 機能追加ごとの仕様書兼タスクチェックリスト（`001_xxx.md` 等）
* `prompts/phase0.md` / `prompts/add_feature.md` / `prompts/review.md`: 初回設計・機能追加・コードレビュー用プロンプト

> **単一ソース（SSOT）**: 本ファイル `AGENTS.md` を行動規範の正本とし、`CLAUDE.md` / `GEMINI.md` は `reifu link` で同期する。各エージェントの設定は `.reifu.jsonc` を編集して `reifu sync` で反映すること。

## 2. プロジェクト完結・安全ルール

* **プロジェクト内完結**: ファイルの作成・編集・削除は必ず本リポジトリ配下に限定し、ホームディレクトリ設定（`~/.claude/` 等）や OS システム領域を書き換えないこと。
* **機密保護**: `.env` / `.env.*` や認証情報の読み書き・コミットを禁止する。
* **破壊的操作の禁止**: `git push` / `git reset --hard` / `rm -rf` などの破壊的・外部影響コマンドを実行しないこと。
* **agy（Antigravity）を動かさない**: agy 以外のエージェントは、`agy` をシェルから実行したり、`reifu run` で `agy`（`antigravity`）を実装・レビュー担当に指定したりしないこと。Antigravity の規約は、ほかの AI から個人のログインで agy を動かすことを禁じている（`reifu sync` が各エージェントの設定でも止める）。agy の担当が要るときは、人に頼むこと。
* **文字コード・改行**: 生成・編集するファイルは UTF-8（BOM なし）・LF（`\n`）に統一すること。

## 3. 自律実行における行動規範

* **仕様優先（YAGNI）**: `docs/design/` および `docs/specs/` に記載のない機能や過剰な抽象化を独断で追加しないこと。
* **知見の還元**: 実装・レビュー中に判明したドメイン仕様・設計判断・環境制約は、`docs/design/` へ簡潔に反映して正本を最新に保つこと。
* **3段階エスカレーション修復ループ（各段階 3 回・計 9 回上限）**:
  1. **Level 1（1〜3 回目）**: 該当関数・ロジック・型不整合の局所修正。
  2. **Level 2（4〜6 回目）**: パッチを整理した上で、テスト前提・OS 差異・環境依存など別レイヤーから構造修正。
  3. **Level 3（7〜9 回目）**: 設計書の受け入れ基準を満たすよりシンプルな代替設計へピボット。
  * 計 9 回で未解決の場合は `BLOCKED_REPORT.md` に試行結果と根本原因をまとめて終了すること。
* **テスト改ざん禁止**: アサーションの緩和・削除・スキップによる見かけ上のグリーン化は厳禁とする。

## 4. テストの回し方（トークンと時間を節約する）

* **変更した範囲から**: まず変更したモジュール・パッケージの速いテストだけを回し、全体のテストは仕上げの確認で回す。
* **詳細出力を付けない**: `-v`・`--verbose`・`--nocapture` などの詳細出力は付けない（成功したテストの出力でトークンを大きく使う）。成功したときは何も出さず、失敗したときは失敗した行だけを抜き出して読む。
* **重い検査は必要なときだけ**: レース検出（Go の `-race`）やサニタイザーは遅く重いので毎回は使わず、並行処理を変えたときの仕上げの確認でだけ使う。
* **終わるまで待つ**: テストはフォアグラウンドで終わるまで待つ。バックグラウンドで動かしてログを何度も見に行かない。
* **プロジェクトのコマンドを使う**: Development commands のコマンド（またはプロジェクトの組み込みの方法）で回し、`make`・`just` などがある前提にしない。

## Development commands

- Setup (Rust) — `cargo fetch`
- Setup (UI) — `npm ci`
- Dev — `npm run tauri dev`
- Format — `cargo fmt --all`
- Lint — `cargo clippy --workspace --all-targets -- -D warnings`
- Typecheck — `npm run typecheck`
- Test (Rust) — `cargo test --workspace`
- Test (UI) — `npm test`
- Build — `npm run tauri build -- --no-bundle`

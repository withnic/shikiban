# Phase 30: 中央の列の進捗と仕様（`docs/specs/022_multi_project_dashboard.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/022_multi_project_dashboard.md`（本フェーズの担当は §3.5・§4.3。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-infra/src/{fs,references}.rs`、`src-tauri/src/{commands,app}.rs`、`ui/src/{project_view,run_view,reifu_panel,main,api}.ts`

## 2. 今回の実装タスク

1. `list_project_docs` / `read_project_doc` を実装する（パスの制限・大きさ・リンクの拒否）。
2. `marked`（最新の安定版を正確なバージョンで指定）の字句解析から DOM を作る `ui/src/markdown.ts` を作る。`innerHTML` を使わない。
3. 「進捗」「仕様」のタブと、フェーズの一覧・完了数の棒・ターミナルで始めたランの表示を作る。
4. `THIRD_PARTY_LICENSES.md` を `scripts/third-party-licenses.ps1` の手順で更新する。

## 3. テスト要件

* `..`・絶対パス・ジャンクション・1 MiB 超・ほかの拡張子の拒否。
* 既定で開く文書の選び方。
* `<script>`・`<img onerror>`・`javascript:` のリンクが要素や属性にならず、文字として出ること。
* タブを切り替えても、ランの更新で「仕様」のスクロール位置が戻らないこと。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/022_multi_project_dashboard.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

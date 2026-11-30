# Phase 25: 進み具合を矢印の流れで見せ、普段の画面から細かい欄を外す（`docs/specs/019_run_flow.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/019_run_flow.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/reifu.rs`（`RunProgress`）・`config.rs`（`General`）・`stage.rs`、`ui/src/run_view.ts`・`reifu_panel.ts`・`project_view.ts`・`settings.ts`・`main.ts`・`styles.css`

## 2. 今回の実装タスク

1. 流れの図（仕様 §3.1）。
2. 段階の欄（§3.2）と詳細を表示する（§3.3）。
3. 設計書と `docs/manual/001_e2e_checklist.md` を更新する。
4. `docs/specs/019_run_flow.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（`docs/manual/001_e2e_checklist.md` §12.14）

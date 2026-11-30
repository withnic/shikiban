# Phase 21: Phase 0 を資料を添えて始める（`docs/specs/015_phase0_references.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/015_phase0_references.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/launch.rs`（`PromptKind`・`plan_agent`）、`src-tauri/src/commands.rs`（`launch_agent`・`append_investigation_phase`）、`ui/src/main.ts`（`handleLaunchAgent`）・`api.ts`（`pickProjectFolder`）・`dialog.ts`

## 2. 今回の実装タスク

1. 「Phase 0 開始」のダイアログで資料を選ぶ（仕様 §3.1）。
2. `add_phase0_references` で `docs/references/` にコピーする（§3.2）。
3. `docs/references/` にファイルがあるとき、Phase 0 の最初の指示に決まった文を足す（§3.3）。
4. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
5. `docs/specs/015_phase0_references.md` の済んだ項目を `- [x]` にする。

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
* 手動確認で見るべき点（資料を添えた Phase 0 で、エージェントが資料を読んでから質問するか）

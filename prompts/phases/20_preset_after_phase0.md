# Phase 20: New では Phase 0 で決めることを勧め、設計のコミットでプリセットを切り替える（`docs/specs/011_preset_after_phase0.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/011_preset_after_phase0.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/008_surface_findings.md`（ツールの警告）・`009_network_investigate_updates.md`（種類の表示・最低バージョン）・`010_path_refresh_and_version.md`
* reifu の `reifu preset apply --json` と `status --json` の `recommended_preset` の形: reifu のリポジトリ（`..eifu`）の `docs/specs/014_preset_after_phase0.md` と `docs/design/02_data_modeling.md`
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`、`docs/reference/reifu_cli.md`
* 既存コード: `ui/src/new_project.ts`・`commit_dialog.ts`・`reifu_panel.ts`・`api.ts`、`src-tauri/src/commands.rs`（New の既定・設計のコミット）、`crates/shikiban-core/src/reifu.rs`、`crates/shikiban-infra/src/reifu_client.rs`

## 2. 今回の実装タスク

1. New・「reifu を導入」のプリセットの選び方を変える（仕様 §3.1）。
2. 設計のコミットのダイアログにプリセットの切り替えを足す（仕様 §3.2）。reifu を呼ぶ処理は、既存の reifu の呼び出しと同じ排他制御・タイムアウトにする。
3. `docs/reference/reifu_cli.md` に `preset apply --json` と `recommended_preset` を足す。
4. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（Phase 0 で決めてから切り替える理由、2 回押しにした理由）。
5. `docs/specs/011_preset_after_phase0.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* reifu は偽の reifu（既存のテストと同じ仕組み）で置き換え、本物の reifu を呼ばない。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（「Phase 0 で決める」で New → Phase 0 → 設計のコミットでの切り替え）

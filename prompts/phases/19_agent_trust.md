# Phase 19: New とラン前の信頼の確認を、全エージェントに広げる（`docs/specs/013_agent_trust.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/013_agent_trust.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/010_path_refresh_and_version.md` §3.4（Codex の信頼）
* `docs/reference/reifu_cli.md` の「エージェントの信頼（reifu 018）」
* 既存コード: `crates/shikiban-core/src/reifu.rs`（`StatusReport`・`CodexTrust`）、`crates/shikiban-infra/src/reifu_client.rs`（`trust_codex`）、`src-tauri/src/runs.rs`（`reifu_run_start`）・`run_checks.rs`（調査・再開）、`crates/fake-reifu/src/main.rs`、`ui/src/api.ts`・`run_checks.ts`・`main.ts`・`limits.ts`（`reifuAgentName`）

## 2. 今回の実装タスク

1. `status --json` の `trust` と `reifu trust --agent … --json` を読む（仕様 §3.3）。
2. New のあととランの前に、未信頼のエージェントをまとめて聞く（§3.1・§3.2）。
3. 「原因を調べる」で Claude Code の未信頼を見分け、信頼して再開する（§3.4）。
4. fake-reifu に `trust` と `reifu trust` を足す。
5. `README.md`、設計書、`docs/reference/reifu_cli.md`、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
6. `docs/specs/013_agent_trust.md` の済んだ項目を `- [x]` にする。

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
* 手動確認で見るべき点（New のあとの確認・ランの前の確認・「信頼して続ける」）

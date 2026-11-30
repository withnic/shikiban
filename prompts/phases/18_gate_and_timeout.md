# Phase 18: ステップの制限時間を選べるようにし、時間切れ・ゲートの失敗を見分ける（`docs/specs/014_gate_and_timeout.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/014_gate_and_timeout.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/reference/reifu_cli.md` の「ゲートと制限時間（reifu 017）」
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/reifu.rs`（`RunOptions`・`args_run`・`StatusReport`・フェーズの記録・`RunProgress`）、`src-tauri/src/run_checks.rs`（調査・再開）・`runs.rs`、`crates/fake-reifu/src/main.rs`、`ui/src/api.ts`・`run_view.ts`・`run_checks.ts`

## 2. 今回の実装タスク

1. `RunOptions.timeout_minutes`（60・90・120）と `--timeout <N>m`（仕様 §3.1）。
2. 調査の `timeout` と、時間を延ばして再開する `RunRecovery.timeout_minutes`（仕様 §3.2）。
3. 調査の `gate_failed`（仕様 §3.3）。
4. `status --json` の `gate` を読み、承認されていなければランを始めずに断る（仕様 §3.4）。
5. 進み具合にゲートの手順を出す（仕様 §3.5）。
6. fake-reifu に `timeout`・`gate_failed` のシナリオと `FAKE_REIFU_GATE` を足す。
7. `README.md`、設計書、`docs/reference/reifu_cli.md`、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
8. `docs/specs/014_gate_and_timeout.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 時間切れからの再開で、ネットワークの設定と Codex の信頼が変わらないことを確かめる。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（制限時間の選択・時間切れからの再開・ゲートの表示と未承認の理由）

# Phase 17: 利用の上限中のエージェントを、復帰するまで選べないようにする（`docs/specs/012_agent_limits.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/012_agent_limits.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/reference/reifu_cli.md` の「利用の上限（reifu 016）」
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/reifu.rs`（`StatusReport`・フェーズの記録）、`crates/shikiban-infra/src/reifu_client.rs`、`src-tauri/src/run_checks.rs`（調査）・`app.rs`、`crates/fake-reifu/src/main.rs`、`ui/src/api.ts`・`run_view.ts`・`project_view.ts`・`settings.ts`・`run_checks.ts`・`main.ts`

## 2. 今回の実装タスク

1. `status --json` の `agent_limits` とフェーズの記録の `failure_kind`・`limit_agent`・`limit_until` を読む（仕様 §3.1）。
2. run 開始のダイアログ・プロジェクトの画面・設定画面に残り時間と「上限を解除」を出す（仕様 §3.2）。
3. 「原因を調べる」で上限を先に判定する（仕様 §3.3）。
4. fake-reifu に `agent_limits`・`failure_kind`・`limits clear` を足す。
5. `README.md`、設計書、`docs/reference/reifu_cli.md`、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
6. `docs/specs/012_agent_limits.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 時刻に依存するテストは、比べる時刻を引数で渡す（今の時刻に頼らない）。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（上限中の Codex の表示・run 開始の理由・「上限を解除」）

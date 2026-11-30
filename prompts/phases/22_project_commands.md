# Phase 22: 作ったプログラムを起動する・インストーラーを作る（`docs/specs/016_project_commands.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/016_project_commands.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/launch.rs`（`plan_agent`・`wrap_program_if_batch`）、`src-tauri/src/commands.rs`（`execute_agent_launch`）・`run_checks.rs`（`project_preset`）、`ui/src/project_view.ts`・`main.ts`

## 2. 今回の実装タスク

1. `project_commands` で `.reifu.jsonc` の `Start`・`Run`・`Package` を読む（仕様 §3.1）。
2. `run_project_command` で外部ターミナルで動かす（§3.2）。
3. プロジェクトの画面のボタン（§3.3）。
4. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
5. `docs/specs/016_project_commands.md` の済んだ項目を `- [x]` にする。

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
* 手動確認で見るべき点（Electron のプロジェクトで「起動」「開発者モードで起動」「インストーラーを作る」が動き、ターミナルが残るか）

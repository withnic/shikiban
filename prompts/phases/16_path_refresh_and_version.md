# Phase 16: 起動したときに PATH を読み直す・バージョンを画面に出す・Codex の信頼を確かめる（`docs/specs/010_path_refresh_and_version.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/010_path_refresh_and_version.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/003_auto_detect_executables.md`（固定の候補）・`005_first_run_setup.md`（§3.7 の `PATH` の読み直し）・`009_network_investigate_updates.md`（§3.5 の最低バージョン）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `src-tauri/src/app.rs`（起動）・`setup.rs`（確認・「再確認」）、`crates/shikiban-infra/src/setup/registry.rs`（`refresh_process_path`）・`mod.rs`（`probe`）、`crates/shikiban-core/src/setup.rs`（`compose_process_path`）・`executables.rs`（固定の候補）、`ui/index.html`（サイドバーの見出し）・`ui/src/main.ts`・`settings.ts`・`first_run_setup.ts`・`api.ts`、`src-tauri/tauri.conf.json`

## 2. 今回の実装タスク

1. 起動したときと「再確認」の前に `PATH` を読み直す（仕様 §3.1）。
2. 固定の候補で見つけたエージェントのフォルダーを `PATH` に足す（仕様 §3.2）。
3. サイドバーの見出し・ウィンドウのタイトル・設定画面にバージョンを出す（仕様 §3.3）。
4. Codex の信頼の確かめとダイアログ、「原因を調べる」の見分け、reifu の最低バージョンを `0.10.0` にする（仕様 §3.4）。reifu の `codex trust --json`・`status --json` の `codex.trust` の形を `docs/reference/reifu_cli.md` に足す（reifu のリポジトリの `docs/design/02` と仕様書 013 から写す）。
5. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（受け継いだ `PATH` を使わずに起動したときに読み直す理由、Codex の信頼を聞いてから書く理由）。
6. `docs/specs/010_path_refresh_and_version.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 本物のレジストリ・プロセスの環境変数を書き換えない（`PathRegistry`・`SetupEnv` を差し替える）。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（インストーラーの最後で起動した shikiban でのランと「原因を調べる」、見出しのバージョン）

# Phase 23: 作ったアプリのアイコンを表示して差し替える（`docs/specs/017_app_icon.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/017_app_icon.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-infra/src/references.rs`（リンクの確認・コピー）、`src-tauri/src/project_commands.rs`・`run_checks.rs`（`project_preset`）、`src-tauri/tauri.conf.json`（CSP）、`ui/src/project_view.ts`・`main.ts`・`api.ts`

## 2. 今回の実装タスク

1. `project_icon` で今のアイコンを読む（仕様 §3.1）。
2. `replace_project_icon` で確かめてから差し替える（§3.2）。
3. プロジェクトの画面の「アイコン」と CSP（§3.1）。
4. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
5. `docs/specs/017_app_icon.md` の済んだ項目を `- [x]` にする。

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
* 手動確認で見るべき点（差し替えたアイコンが、起動したウィンドウとインストーラー・インストールしたアプリに出るか）

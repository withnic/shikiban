# Phase 27: 作ったインストーラーをフォルダーで開く（`docs/specs/021_open_installer_folder.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/021_open_installer_folder.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-infra/src/app_icon.rs`・`launch.rs`、`src-tauri/src/project_commands.rs`・`app.rs`、`ui/src/project_commands.ts`・`api.ts`・`main.ts`

## 2. 今回の実装タスク

1. `shikiban-infra::installer` で出力先フォルダー直下から最新のインストーラー（`.exe` / `.msi`）を検出する（仕様 §3.1）。
2. `shikiban-infra::launch::reveal_in_explorer` と `project_installer` / `open_project_installer_folder` IPC を実装する（§3.1・§3.2）。
3. プロジェクト画面の「作ったプログラム」欄に「フォルダーで開く」ボタンを追加する（§3.3）。
4. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に日付付きで判断を足す。
5. `docs/specs/021_open_installer_folder.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテスト（ジャンクション脱出拒否・サブディレクトリ除外・出力先優先順・UI の有無切り替え）をすべて足す。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（`docs/manual/001_e2e_checklist.md` §12.16）

# Phase 13: 2 回目の手動確認で見つかったこと（`docs/specs/008_surface_findings.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/008_surface_findings.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/005_first_run_setup.md`・`006_gemini_lower_priority.md`・`007_setup_progress_and_queue.md`
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/setup.rs`（項目の定義・導入方法・メッセージ）、`crates/shikiban-infra/src/setup/`（導入の実行・npm）、`src-tauri/src/setup.rs`（`SetupManager`・待ち行列）、`crates/shikiban-core/src/state.rs`（`new_defaults`）、`src-tauri/src/commands.rs`、`ui/src/new_project.ts`・`settings.ts`・`first_run_setup.ts`

## 2. 今回の実装タスク

1. Codex の行の導入方法を npm（`@openai/codex`）に変える（仕様 §3.1）。
2. 導入を始める前と再確認で、裏で動いているインストーラーを確かめる（仕様 §3.2）。プロセスの一覧を取る処理は差し替えられるようにする。`windows-sys` に機能を足すときは、ライセンスの一覧（`scripts/third-party-licenses.ps1`）を更新する。
3. 「コマンドが見つかりませんでした」のメッセージを変える（仕様 §3.3）。
4. UI: New の作る場所をワークスペースのリストから選べるようにし、ワークスペースに足すチェックを出す（仕様 §3.4）。New が成功したときだけ `workspace_dirs` に足す。
5. UI: 設定画面のワークスペースの説明を足す（仕様 §3.4）。
6. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（Codex を npm にする理由、裏のインストーラーをプロセス名で確かめる理由、ワークスペースを New の作る場所にする理由）。
7. `docs/specs/008_surface_findings.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 本物の winget・npm・ネットワーク・プロセスの一覧を使わない（偽物と差し替えで確かめる）。
* Codex を winget で入れる前提の既存のテストは、仕様に合わせて期待を直す。アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（Node.js のない PC での Codex の行、Visual Studio Installer が動いている間の「入れる」、ワークスペースが 0 件のときの New）

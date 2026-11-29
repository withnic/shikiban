# Phase 11: Gemini を目立たせない（`docs/specs/006_gemini_lower_priority.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/006_gemini_lower_priority.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/005_first_run_setup.md`（初回のセットアップ画面）、`docs/specs/003_auto_detect_executables.md`（実行ファイルの解決）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/config.rs`（`builtin_agents`・差分の保存）、`crates/shikiban-core/src/setup.rs`（セットアップの項目・必須の判定）、`crates/shikiban-infra/src/setup/`（環境の読み直し）、`src-tauri/src/setup.rs`、`ui/src/first_run_setup.ts`・`settings.ts`

## 2. 今回の実装タスク

1. `builtin_agents` の並び順を変え、Gemini を既定で無効にする（仕様 §3.1）。
2. セットアップ画面の Gemini の行を条件付きにし、最後に置いて一言を添える。環境変数は空でない値があるかだけを見る。行から入れたら設定で有効にする（仕様 §3.2）。
3. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する（仕様 §3.3）。`docs/design/03` の ADR に、日付付きで判断を足す。
4. `docs/specs/006_gemini_lower_priority.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 環境変数はテストの中で組み立てて渡し、実際の環境変数を変えない。本物の winget・npm・ネットワークを使わない（005 と同じ偽物を使う）。
* 並び順や既定の有効・無効を前提にした既存のテストは、仕様に合わせて期待を直す。アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果

# Phase 14: ネットワークの確認・原因の調査・種類の表示・公開前のチェック（`docs/specs/009_network_investigate_updates.md` の §3.1〜§3.4）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/009_network_investigate_updates.md`（本機能の正式仕様書・受け入れ基準チェックリスト。本フェーズは §3.1〜§3.4 とその受け入れ基準を担当）
* `docs/reference/reifu_cli.md`（reifu の出力の形。reifu の 010〜012 の `--json` の形はここに足してから使う）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `ui/src/reifu_panel.ts`（ランの開始・`BLOCKED` の表示）・`main.ts`・`api.ts`、`src-tauri/src/commands.rs`・`runs.rs`、`crates/shikiban-core/src/reifu.rs`・`launch.rs`（`PromptKind`）・`config.rs`（`[prompts]`）、`crates/fake-reifu/`

## 2. 今回の実装タスク

1. reifu の 010・011 の出力の形（`scan --json`・`sandbox network --json`・`status --json` の `sandbox`・`secret_scan_failed`）を `docs/reference/reifu_cli.md` に足す（reifu のリポジトリの `docs/design/02` と仕様書 010・011 から写す）。
2. ランの前のネットワークの確認（仕様 §3.1）。
3. 「原因を調べる」と、ネットワーク・秘密情報の見分け、`PromptKind::Investigate` と設定の `[prompts].investigate`（仕様 §3.2）。
4. プロジェクトの種類の表示（仕様 §3.3）。
5. 公開前のチェックの画面（仕様 §3.4）。
6. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（ネットワークを許すかを確かめる理由、shikiban で見分けるものとエージェントに任せるものの分け方、種類を reifu を呼ばずに読む理由）。
7. `docs/specs/009_network_investigate_updates.md` の §3.1〜§3.4 の受け入れ基準のうち済んだものを `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準のうち、本フェーズの担当分のテストをすべて足す。
* 本物の reifu・エージェント・ネットワーク・GitHub を使わない（偽の reifu `crates/fake-reifu` に必要な出力を足して使う）。
* ログの文字列で見分けるテストは、§3.2 の文字列ごとと、`true` のときに出ないことを確かめる。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（`network_access: false` で止まった既存のプロジェクトでの「原因を調べる」と「ネットワークを許して続ける」）

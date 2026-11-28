# Phase 8: 機能追加のあとに新しいフェーズだけを実行する（`docs/specs/004_run_new_phases.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/004_run_new_phases.md`（本フェーズの仕様と受け入れ基準。すべて本フェーズの担当）
* `docs/reference/reifu_cli.md`（`run --skip-completed` と `runner.pending_phases`。reifu の仕様はこれを正とする）
* `docs/design/02_data_modeling.md`（§2.3 reifu の出力、§4.2 段階）
* `docs/design/03_architecture.md`
* 既存の実装: `crates/shikiban-core/src/reifu.rs`（`StatusReport`・`run` の引数）、`crates/shikiban-core/src/stage.rs`、`crates/fake-reifu`、`ui/src/run_view.ts`、`ui/src/project_view.ts`
* プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。

## 2. 今回の実装タスク

1. `shikiban-core::reifu`: `runner.pending_phases` を `Option<Vec<String>>` で読む。`run` の引数に `--skip-completed` を足し、`--resume` との同時指定を拒否する。
2. `shikiban-core::stage`: 仕様 §3.2 のとおりに `ready` / `done` の判定を変える。「次にやること」に新しいフェーズの名前を出す。
3. `crates/fake-reifu`: 仕様 §4 のシナリオを足す。
4. `src-tauri`: ランの開始の IPC で `skip_completed` を受け取り、`core::reifu` に渡す。
5. `ui`: run の開始ダイアログに「完了済みのフェーズを飛ばす（--skip-completed）」を足し、既定値と排他を仕様 §3.3 のとおりにする。
6. `docs/design/02`・`03` を更新し、ADR に日付付きで判断を足す。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* テストで本物の reifu や AI エージェントを起動しない（fake-reifu を使う）。

## 4. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* `docs/specs/004_run_new_phases.md` の済んだ項目を `- [x]` にする（手動確認は除く）。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の手順（仕様 §4 の最後の項目）

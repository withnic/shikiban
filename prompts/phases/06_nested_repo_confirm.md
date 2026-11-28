# Phase 6: 入れ子のリポジトリの確認（`docs/specs/002_nested_repo_confirm.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/002_nested_repo_confirm.md`（本フェーズの仕様と受け入れ基準。すべて本フェーズの担当）
* `docs/design/02_data_modeling.md`（§5.2 エラー）
* `docs/design/03_architecture.md`（§4 Git の操作の制限と入れ子の記述、ADR）
* 既存の実装: `src-tauri/src/commands.rs` の `preview_setup` / `apply_setup` / `apply_setup_on_disk` / `init_git_if_needed`、`crates/shikiban-core/src/reifu.rs` の `SetupRequest`、`crates/shikiban-core/src/path_policy.rs` の `FsProbe`、`ui/src/new_project.ts`、`ui/src/api.ts`
* プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。reifu の仕様が要るときは `docs/reference/reifu_cli.md` を見る。

## 2. 今回の実装タスク

1. `shikiban-core`: 親のリポジトリの検出（仕様 §3.1）を `FsProbe` の上の純粋関数として足す。`SetupRequest` に `allow_nested_repo`（`#[serde(default)]`）を足す。エラーコード `nested_repo_unconfirmed` を足す。
2. `src-tauri`: `preview_setup` の戻り値を `SetupPreview` に変える。`apply_setup` で reifu を実行する前に再検出し、確認がなければ拒否する（仕様 §3.2）。
3. `ui`: `api.ts` の型を合わせ、`new_project.ts` の確認画面に警告とチェックボックスを足す。`nested_repo_unconfirmed` で確認画面に戻す（仕様 §3.3）。
4. `docs/design/02`・`03` を更新し、`03` の「MVP ではこのままとし、必要になったら導入前に確認を出す」を新しい動きに書き換える。ADR に日付付きで判断を足す。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* `git init` の確認は一時ディレクトリと本物の `git` で行い、グローバル設定を変えない（既存の `git_client` のテストと同じ方法）。
* テストで本物の reifu や AI エージェントを起動しない（fake-reifu を使う）。

## 4. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* `docs/specs/002_nested_repo_confirm.md` の済んだ項目を `- [x]` にする（手動確認は除く）。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の手順（仕様 §4 の最後の項目）

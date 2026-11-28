# Phase 7: 実行ファイルの自動検出（`docs/specs/003_auto_detect_executables.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/003_auto_detect_executables.md`（本フェーズの仕様と受け入れ基準。すべて本フェーズの担当）
* `docs/design/02_data_modeling.md`（§1 ビジネスルール、§2.1 設定ファイル、§5.2 エラー）
* `docs/design/03_architecture.md`（実行ファイルの解決、子プロセス、ADR）
* 既存の実装: `crates/shikiban-infra/src/exec.rs`（`resolve_executable` / `resolve_executable_with_env`）、`crates/shikiban-infra/src/reifu_client.rs` と `git_client.rs` の実行ファイルの解決、`crates/shikiban-infra/src/launch.rs`、`src-tauri/src/commands.rs`（`launch_agent` / `open_in_editor`）、`src-tauri/src/settings.rs`、`ui/src/settings.ts`、`ui/src/api.ts`
* プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。reifu の仕様が要るときは `docs/reference/reifu_cli.md` を見る。

## 2. 今回の実装タスク

1. `shikiban-core`: 既知のインストール先の表（仕様 §3.2）と、GoLand のフォルダー名からバージョンを読んで比べる処理を、ファイルシステムに触れない純粋関数として足す。
2. `shikiban-infra::exec`: 解決の順序（仕様 §3.1）を実装する。環境変数とファイルシステムはテストで差し替えられるようにする（既存の `resolve_executable_with_env` と同じく、テストで実際の環境変数を変えない）。reifu・Git・エージェント・エディターの解決をすべてここを通すようにする。
3. `src-tauri`: 起動時と設定の再読み込みのあとに一括検出してイベントを送る。「探し直す」の IPC を足す（仕様 §3.3・§3.4）。
4. `ui`: 設定画面に「実行ファイル」の欄と「探し直す」ボタンを足す。
5. `docs/design/02`・`03` を更新し、ADR に日付付きで判断を足す（検出結果は設定に書かない・キャッシュしない理由）。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 既知の場所のテストは一時ディレクトリに偽の `ProgramFiles` / `LOCALAPPDATA` などを作って行い、本物の Program Files を当てにしない。
* テストで本物の reifu や AI エージェント、エディターを起動しない。

## 4. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* `docs/specs/003_auto_detect_executables.md` の済んだ項目を `- [x]` にする（手動確認は除く）。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の手順（仕様 §4 の最後の項目）

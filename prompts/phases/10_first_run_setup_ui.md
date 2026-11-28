# Phase 10: 初回起動時のセットアップ — 画面と仕上げ（`docs/specs/005_first_run_setup.md` の後半）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/005_first_run_setup.md`（本機能の仕様と受け入れ基準。Phase 9 で済んでいない項目はすべて本フェーズの担当）
* `docs/design/01_project_overview.md`（ワークフロー）
* `docs/design/02_data_modeling.md`（§1 ビジネスルール、§5.2 エラー）
* `docs/design/03_architecture.md`（§2.2 IPC、§4 セキュリティ境界、§6 ADR。Phase 9 で足した ADR を含む）
* 既存の実装: Phase 9 で足した `shikiban-core` / `shikiban-infra` のセットアップの処理、`src-tauri/src/commands.rs`（`launch_agent`）、`src-tauri/src/settings.rs`（`executables-detected` の一括検出）、`ui/src/settings.ts`、`ui/src/new_project.ts`、`ui/src/project_view.ts`、`ui/src/api.ts`
* `README.md`、`scripts/install.ps1`
* プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。

## 2. 今回の実装タスク

1. `src-tauri`:
   * IPC を足す: 全項目の確認、1 項目の導入（項目の種類だけを受け取る）、足りない必須のまとめての導入、導入の中止、Git の名前とメールアドレスの設定、エージェントを `%USERPROFILE%` で起動（仕様 §3.8。エージェントの ID だけを受け取る）。
   * 導入の出力と状態の変化をイベントで UI に送る。導入のあとは `PATH` を取り直し（仕様 §3.7）、その項目と 003 の一括検出をやり直す。
   * 起動時に項目を確かめ、結果を UI に送る（起動を待たせない）。
   * New・導入のプレビューの結果に、選んだプリセットに足りないツールを含める（仕様 §3.9）。
2. `ui`:
   * セットアップ画面（仕様 §3.2〜§3.5・§3.8）: 必須と任意（「使うプリセットに応じて」）に分けた行、行ごとの「入れる」、「足りない必須の項目をまとめて入れる」、「中止」、ログ欄（直近 500 行）、Git の名前とメールアドレスの入力欄、「ターミナルで起動」、「再確認」。管理者の確認の画面が出ることと、ログインは判定できないことの説明。
   * 起動時に必須が欠けていれば開き、閉じたら次に起動するまで開かない。欠けている間はプロジェクトの画面の上にバナーを出す（仕様 §3.1）。
   * 設定画面に「セットアップ」ボタン。
   * New・導入のプレビューに、プリセットのツールがないときの警告と「セットアップを開く」。
3. README の Quick Start と「使い始める前に」を仕様 §3.10 のとおりに書き換え、`scripts/install.ps1` を消す。README の「開発」の節と `scripts/setup.ps1` は変えない。
4. `docs/design/01`・`02`・`03` を更新する（仕様 §4 の該当項目）。§4 のセキュリティ境界に、shikiban が書く場所が増えたこと（`%LOCALAPPDATA%\Programs\reifu\`・`HKCU\Environment` の `Path`）と、作業ディレクトリの例外（仕様 §3.8）を書く。ADR に日付付きで判断を足す。

## 3. テスト要件

* 仕様 §4 の受け入れ基準のうち、Phase 9 で済んでいない項目のテストをすべて足す（画面の開き方とバナー、行の状態の表示、導入中の無効化と中止、ログ欄の上限、Gemini の行の無効化、プレビューの警告、「ターミナルで起動」の作業ディレクトリと指示なし）。
* IPC は項目の種類と ID だけを受け取り、UI から winget の ID・パス・任意の引数を渡せないことをテストで確かめる。
* テストで本物の winget・npm・GitHub・AI エージェントを起動しない。

## 4. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* `scripts/third-party-licenses.ps1 -Check` が通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* `docs/specs/005_first_run_setup.md` の済んだ項目を `- [x]` にする（手動確認は除く）。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の手順（仕様 §4 の最後の項目）

# Phase 35: 機能追加ごとのワークツリー（`docs/specs/023_worktree_tree.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/023_worktree_tree.md`（本フェーズの担当は §3.6・§3.9・§4.3。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/specs/022_multi_project_dashboard.md` と `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-core/src/{reifu,path_policy,launch}.rs`、`crates/shikiban-infra/src/{reifu_client,git_client,exec}.rs`、`crates/fake-reifu/src/main.rs`、`src-tauri/src/commands.rs`、`ui/src/{main,project_view,reifu_panel,api}.ts` と既存のダイアログ

## 2. 今回の実装タスク

1. 名前の検査と `reifu worktree add` の引数・JSON の読み取りを作る。
2. `create_feature_worktree` を実装する（条件の確認・作成・仲間の確認・リンクと同期のやり直し・警告）。
3. `fake-reifu` に `worktree add` を足す（成功と、リンクの段階で終了コード 1 になる実物の形）。
4. 「機能追加を始める」のダイアログと、作成後の選択・対話の開始を作る。

## 3. テスト要件

* 名前の境界値・予約名・重複・未コミットの変更。
* 終了コード 1 で作成済みの場合、作成されていない場合、JSON の `path` が別のフォルダーの場合。
* bare 構成と通常のリポジトリでの既定の選択、二重の実行の防止、対話の起動の失敗。
* git を使うテストは一時フォルダーの本物のリポジトリで行い、ユーザーの git 設定に依存しない（既存のテストの環境変数の渡し方にそろえる）。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。`fake-reifu` の出力は仕様に書いた実物の形に合わせる。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/023_worktree_tree.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 変わった設計を `docs/design/` に簡潔に反映する。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* このリポジトリ自身の `.bare`・ほかのワークツリー・ブランチを変えない。一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

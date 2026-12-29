# Phase 33: ワークツリーのグループと基準との差（`docs/specs/023_worktree_tree.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/023_worktree_tree.md`（本フェーズの担当は §3.1〜§3.3・§3.5 の IPC・§4.1。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/specs/022_multi_project_dashboard.md` と `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-core/src/{state,path_policy}.rs`、`crates/shikiban-infra/src/{fs,git_client}.rs`、`src-tauri/src/{commands,overview,app}.rs`、`ui/src/api.ts`

## 2. 今回の実装タスク

1. `shikiban-infra` に、git を起動せず共通ディレクトリー・ワークツリー・ブランチを読むモジュールを作る。
2. `ProjectListItem` に `group_key` / `group_name` / `branch` / `is_base` を足し、グループの仲間を一覧と「一覧にあるパス」（`known_project_paths`）に含める。
3. 仲間の選択で登録を増やさない、グループごとの登録解除、消えたワークツリーの付け替えを実装する。
4. `get_project_overview` に `worktree`（基準との差）を足す。`ui/src/api.ts` の型も合わせる。

## 3. テスト要件

* 本物の `git worktree add` で作った bare 構成と通常のリポジトリでの検出、基準の選び方、切り離された HEAD。
* 指し返していない `.git`、ジャンクション、64 KiB 超、壊れた `commondir` / `gitdir`。
* `ahead` / `behind` / `dirty` の値と、git が失敗したときに概要が残ること。
* git を使うテストは一時フォルダーの本物のリポジトリで行い、ユーザーの git 設定に依存しない（既存のテストの環境変数の渡し方にそろえる）。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。`fake-reifu` の出力は仕様に書いた実物の形に合わせる。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/023_worktree_tree.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 変わった設計を `docs/design/` に簡潔に反映する。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* このリポジトリ自身の `.bare`・ほかのワークツリー・ブランチを変えない。一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

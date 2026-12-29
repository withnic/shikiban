# Phase 36: マージと片付け（`docs/specs/023_worktree_tree.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/023_worktree_tree.md`（本フェーズの担当は §3.7・§3.8・§3.9・§4.4・§4.5。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/specs/022_multi_project_dashboard.md` と `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-infra/src/{git_client,reifu_client,exec}.rs`、`crates/shikiban-core/src/{launch,config,reifu}.rs`、`crates/fake-reifu/src/main.rs`、`src-tauri/src/{commands,chat,runs,overview}.rs`、`ui/src/{main,project_view,chat,api}.ts`

## 2. 今回の実装タスク

1. `preview_worktree_merge` / `merge_worktree` を実装する（条件の調べ直し・早送り・マージコミット・失敗時の復帰）。
2. `resolve_merge` の指示と起動を実装する。
3. `preview_worktree_removal` / `remove_worktree` を実装し、`fake-reifu` に `worktree remove` を足す。
4. 中央の列のボタン・押せない理由・確認ダイアログと、成功後の取り直し・選択・会話の片付けを作る。
5. README・`docs/design/`・`docs/manual/001_e2e_checklist.md`（12.21 以降）を更新する。

## 3. テスト要件

* 本物の git での早送り・マージコミット・衝突（作業フォルダーと `HEAD` が変わらないこと）・先頭が変わった場合・フックの失敗からの復帰。
* 取り込んでいない・未コミットの変更がある・基準・動いているランやチャットがある場合の拒否。
* `--dry-run` の `path` / `branch` が対象と違うときに削除を実行しないこと。`--force` を渡さないこと。
* `.env` が一覧の先頭に出て、中身を読まないこと。
* git を使うテストは一時フォルダーの本物のリポジトリで行い、ユーザーの git 設定に依存しない（既存のテストの環境変数の渡し方にそろえる）。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。`fake-reifu` の出力は仕様に書いた実物の形に合わせる。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/023_worktree_tree.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 変わった設計を `docs/design/` に簡潔に反映する。 未チェックの受け入れ基準が残る場合は理由を仕様書に書く。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* このリポジトリ自身の `.bare`・ほかのワークツリー・ブランチを変えない。一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

# Phase 28: reifu 0.20 への対応と bare 構成の検出（`docs/specs/022_multi_project_dashboard.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/022_multi_project_dashboard.md`（本フェーズの担当は §3.1・§3.2・§4.1。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-core/src/{reifu,stage,state,setup}.rs`、`crates/shikiban-infra/src/{fs,reifu_client}.rs`、`crates/fake-reifu/src/main.rs`、`src-tauri/src/{runs,run_checks,updates,commands}.rs`、`ui/src/{run_view,api,projects}.ts`

## 2. 今回の実装タスク

1. `args_run`・`RunOptions`・開始ダイアログから `skip_completed` をなくし、「フェーズを選んで始める」に `--force` を付ける。
2. 開始ダイアログの既定を「レビューなし」にする（仕様 §3.1）。
3. 担当のキーを `agent` に変え、古いキーを alias で受ける。最低バージョンを `0.20.0` にする。
4. 段階の判定・プリセットの表示名・ネットワークの確認の対象を直す。
5. `fake-reifu` を 0.20 の形に直し、廃止されたフラグをエラーにする。
6. bare 構成のワークツリーの検出・表示名・`<hub>` の追加を実装する。
7. `docs/design/02`・`03` の該当箇所を直し、`03` の ADR に日付付きで判断を足す。

## 3. テスト要件

* 0.20 の `run_started` / `run_plan` / `logs --json` の見本と、古いキーの見本の両方を解析するテスト。
* 開始ダイアログの既定（初回・前回レビューあり・保存済みの `no_review: false`）。
* 引数の組み合わせ（始める・再開・`--from`・`--phase`）と、`--resume` に `--force` が付かないこと。
* 一時フォルダーでの bare 構成の検出（`<hub>/main`・`<hub>/worktrees/x`・ジャンクション・`.git` なし・`.reifu.jsonc` なし）。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/022_multi_project_dashboard.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

# Phase 31: AI チャットの実行（`docs/specs/022_multi_project_dashboard.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/022_multi_project_dashboard.md`（本フェーズの担当は §3.6（画面を除く）・§4.4。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-core/src/{launch,config,error}.rs`、`crates/shikiban-infra/src/{exec,launch,reifu_client}.rs`、`src-tauri/src/{runs,app}.rs`

## 2. 今回の実装タスク

1. `shikiban-core::chat` に、AI の列挙（Codex は実行できないダミー。仕様 §3.6）・引数の組み立て・標準入力の本文・会話 ID の検査・出力の解析（行 → イベント）を作る。
2. `shikiban-infra` に、標準入力へ書いて閉じ、stdout / stderr を別スレッドで読み、プロセスツリーごと止められる実行を作る。`.cmd` は今の `cmd.exe` の包み方に従う。
3. `src-tauri/src/chat.rs` に `chat_send` / `chat_cancel` / `chat_reset` と `chat-event`、終了時の一括停止を作る。
4. `docs/design/02`・`03` に、チャットの用語・セキュリティ境界（自由な文字列は標準入力だけ）・ADR を足す。

## 3. テスト要件

* Claude と Antigravity × 権限 2 つ × 新規・続きの引数。`codex` を断り、プロセスを起動しないこと。本文がどの引数にも含まれないこと。
* 仕様 §3.6 の各イベントの見本（Claude の差分と全文が二重にならない、Antigravity の `status` が `ERROR`）。
* 本文の上限・空白だけ・不正な会話 ID の拒否。同時送信とランの実行中の編集の拒否。
* テスト用の短い偽プロセスで、途中の停止・異常終了・stderr の末尾を確かめる。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/022_multi_project_dashboard.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

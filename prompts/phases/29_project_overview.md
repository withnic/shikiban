# Phase 29: 全プロジェクトの状態と左の列（`docs/specs/022_multi_project_dashboard.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/022_multi_project_dashboard.md`（本フェーズの担当は §3.3・§3.4・§4.2。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `crates/shikiban-core/src/{reifu,stage}.rs`、`crates/shikiban-infra/src/reifu_client.rs`、`src-tauri/src/{commands,app,runs}.rs`、`ui/src/{projects,main,api}.ts`

## 2. 今回の実装タスク

1. `reifu ps --json` / `phase list --json` の型・引数・解析と、`progress` の分解を `shikiban-core` に足す。
2. `get_project_overview` / `list_running` の IPC を足す（一覧にあるパスだけを受け付ける）。
3. UI に、取り直しの間隔・同時数・失敗時の保持を扱う純粋なモジュールを作り、時計を差し替えてテストできるようにする。
4. 左の列に状態・進み・ステップ・担当 AI・件数を出す。
5. `fake-reifu` に `ps` と `phase list` を足す。

## 3. テスト要件

* `progress` の分解（通常・ゲート・`waiting_input`・知らない形）と担当の決め方。
* `logs` の失敗でも項目が残ること。一覧にないパスの拒否。
* 同時 4 つまで・重ねて呼ばない・失敗時に前の値を残すこと・ランの終了で取り直すこと。
* shikiban で始めたランと `ps` の同じランが二重に出ないこと。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/022_multi_project_dashboard.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

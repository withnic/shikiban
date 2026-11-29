# Phase 12: セットアップ画面の進み具合と待ち行列（`docs/specs/007_setup_progress_and_queue.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/007_setup_progress_and_queue.md`（本機能の正式仕様書・受け入れ基準チェックリスト。すべて本フェーズの担当）
* `docs/specs/005_first_run_setup.md`（初回のセットアップ画面）、`docs/specs/006_gemini_lower_priority.md`
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `src-tauri/src/setup.rs`（`SetupManager`・単体とまとめての導入・中止・状態のイベント）、`crates/shikiban-core/src/setup.rs`、`crates/shikiban-infra/src/setup/`（`runner.rs` の中止）、`ui/src/first_run_setup.ts`・`main.ts`・`api.ts`

## 2. 今回の実装タスク

1. `SetupManager` に待ち行列を持たせ、単体の「入れる」・まとめての導入・取り消し・中止を待ち行列で扱う（仕様 §3.2）。状態のイベントと `setup_get_status` に、待ち行列と各項目の開始時刻・最後のログの行を足す。
2. 導入中の「再確認」で、導入中・待機中の行の状態を上書きしない（仕様 §3.3）。
3. UI: 導入中の行の経過時間・最後のログの行・winget の注意、ログの欄の位置、待機中・取り消す、押せない理由、再確認の結果、中止のあとの一言（仕様 §3.1・§3.4〜§3.6）。
4. UI: 設定済みの Git の名前とメールアドレスを「変更」から直せるようにする（仕様 §3.7）。
5. UI: 導入中も閉じられるようにし、メインの画面に導入中・終わったことの表示を出す（仕様 §3.3）。
6. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（同時に導入せず待ち行列にする理由、進み具合を winget の出力から読まない理由）。
7. `docs/specs/007_setup_progress_and_queue.md` の済んだ項目を `- [x]` にする。

## 3. テスト要件

* 仕様 §4 の受け入れ基準にあるテストをすべて足す。
* 本物の winget・npm・ネットワークを使わない（005 と同じ偽物を使う）。時間のかかる導入は、偽物で待ちを作って確かめる。
* UI の経過時間は、時刻とタイマーを差し替えて確かめる（実際に待たない）。
* 導入中にすべてを押せなくすることを前提にした既存のテストは、仕様に合わせて期待を直す。アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（新しいアカウントでの winget の初回、中止のあとの再確認）

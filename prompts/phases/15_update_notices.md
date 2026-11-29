# Phase 15: reifu と shikiban の更新の知らせ（`docs/specs/009_network_investigate_updates.md` の §3.5・§3.6）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/009_network_investigate_updates.md`（本機能の正式仕様書・受け入れ基準チェックリスト。本フェーズは §3.5・§3.6 とその受け入れ基準を担当）
* `docs/reference/reifu_cli.md`（reifu の出力の形。reifu の 010〜012 の `--json` の形はここに足してから使う）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md`
* 既存コード: `crates/shikiban-core/src/setup.rs`（reifu の行・`REIFU_LATEST_RELEASE_URL`）、`crates/shikiban-infra/src/setup/`（`reifu_download.rs`）、`src-tauri/src/setup.rs`・`app.rs`・`main.rs`、`crates/shikiban-core/src/state.rs`、`ui/src/first_run_setup.ts`（上の欄）・`settings.ts`・`main.ts`、`src-tauri/tauri.conf.json`、`src-tauri/capabilities/`、`.github/workflows/release.yml`、`scripts/third-party-licenses.ps1`

## 2. 今回の実装タスク

1. reifu の 012 の出力の形（`version --check --json`・`update --json`）を `docs/reference/reifu_cli.md` に足す。
2. reifu の最低バージョンの定数と「更新が必要」、新しい版の知らせ・「更新する」・「今回は見送る」（仕様 §3.5）。最低バージョンの値は、仕様 §3.5 に書かれた値にする。
3. `tauri-plugin-updater` を足し、`tauri.conf.json`・capabilities・起動時と設定画面の確かめ・上の欄の知らせを作る（仕様 §3.6）。依存を足したら `scripts/third-party-licenses.ps1` で一覧を作り直す。
4. `.github/workflows/release.yml` で署名・`.sig`・`latest.json`・`checksums.txt` を Release に上げる（仕様 §3.6）。秘密鍵は Build のステップの `env` だけに渡す。
5. 上の欄の並び（仕様 §3.6）。
6. `README.md`、設計書、`docs/manual/001_e2e_checklist.md` を更新する。`docs/design/03` の ADR に、日付付きで判断を足す（勝手に更新しない理由、shikiban は署名で確かめる理由と reifu は `checksums.txt` で確かめる理由、鍵をなくしたときの影響）。
7. `docs/specs/009_network_investigate_updates.md` の残りの受け入れ基準のうち済んだものを `- [x]` にする（CI の実際の確認は手動確認なので、ワークフローの変更が済んだら `- [x]` にしてよい）。

## 3. テスト要件

* 仕様 §4 の受け入れ基準のうち、本フェーズの担当分のテストをすべて足す。
* 本物の reifu・エージェント・ネットワーク・GitHub を使わない（偽の reifu `crates/fake-reifu` に必要な出力を足して使う）。
* 更新の機能は差し替えられるようにし、本物の更新・再起動をしない。秘密鍵をテストやリポジトリに置かない。
* 既存のテストの期待を直すときは、アサーションを消したり緩めたりしない。

## 4. 完了条件

* `AGENTS.md` の Development commands（fmt・clippy・Rust と UI のテスト・typecheck・ビルド）と `reifu hook verify` がすべて通ること。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認で見るべき点（タグの push のあとの Release の中身、`v0.1.3` から次の版への更新、古い reifu での「更新が必要」）

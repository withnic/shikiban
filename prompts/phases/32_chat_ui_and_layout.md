# Phase 32: AI チャットの画面と 3 列のレイアウト（`docs/specs/022_multi_project_dashboard.md`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3段階エスカレーション修復ループ）
* `docs/specs/022_multi_project_dashboard.md`（本フェーズの担当は §3.6 の画面・§3.7・§4.5。ほかの節は前後のフェーズの担当なので先に作らない）
* `docs/design/01_project_overview.md` 〜 `03_architecture.md` の関係する節
* 既存コード: `ui/index.html`、`ui/src/{main,api,markdown,project_view}.ts`、`ui/src/styles.css`、`src-tauri/tauri.conf.json`、`README.md`、`docs/manual/001_e2e_checklist.md`

## 2. 今回の実装タスク

1. 右の列（AI のタブ・会話・入力・送信・停止・新しい会話・権限）を `ui/src/chat.ts` に作る。会話の状態は「プロジェクト × AI」ごとに持つ。Codex のタブは「準備中」のダミーにする。
2. 3 列のレイアウトと、右の列の畳み方を作る。
3. README（画面・reifu 0.20.0 以上・bare 構成・チャットの権限と履歴）、設計書、手動確認の手順（12.17 以降）を更新する。
4. 仕様 022 と設計書の間に矛盾が残っていないか見直す。

## 3. テスト要件

* 会話がプロジェクト・AI の間で混ざらないこと。古い `turn` のイベントを捨てること。
* 変換の確定の Enter で送らないこと。送信中の二重送信の防止。
* 既定が「相談だけ」で、ランの実行中は「編集も許可」で送れず理由が出ること。
* Codex のタブで入力・送信が無効になり、`chat_send` が呼ばれないこと。
* 件数と文字数の上限。
* 実際の AI や本物の reifu を呼ぶテスト、実時間を待つテストを作らない。
* 仕様が変わって既存のテストの期待を直すときは、新しい仕様に合わせて書き換え、アサーションを消したり緩めたりしない。

## 4. 完了条件

* 次がすべて通ること: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`。
* `docs/specs/022_multi_project_dashboard.md` の担当の受け入れ基準のうち、テストで確かめたものを `- [x]` にする。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループで直す。9 回で解決しなければ `BLOCKED_REPORT.md` にまとめて終了する。
* 一時ファイル・デバッグ出力を残さない。コミットは実行環境が行うので、自分でコミットしない。

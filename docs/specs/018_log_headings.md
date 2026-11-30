# 018_log_headings — ログに出どころの見出しを挟み、担当の報告で止まった理由を出す

## 1. 背景・目的

実地テスト（2026-11-30）で、ランのログがどのフェーズ・ステップ・担当の出力かわからなかった。`RunProgress` は `log` の行を足すだけだった。また reifu 0.12 系（reifu 022）は、レビュー担当の判定（`review_failed`）と実装担当の報告（`implement_incomplete`）で止まるようになったので、調査のダイアログで理由を出す。

## 2. スコープ

### In-Scope
* ステップが始まったとき（`step_started`）と、`log` の出どころ（フェーズ・ステップ・担当）が変わったときに、`── <phase> / <step> / <agent> ──` の見出しを 1 行挟む（担当がなければ `── <phase> / <step> ──`）
* 調査の `agent_report`（`phase`・`kind`・`error`）
* 設計書・手動確認の手順の更新

### Out-of-Scope
* reifu の変更（`RunEvent` に `phase`・`step`・`agent` がすでにある）
* 中止の動き（すでに「中止」と出て、変更は残り、再開できる。手動確認で確かめる）

## 3. 詳細仕様

* 見出しは出力がまだなくても `step_started` で出す。同じ出どころの `log` が続くあいだは出さない。`phase` か `step` がないイベントでは出さない。見出しもログの 500 行に数える。
* `logs --json` のフェーズの `failure_kind` が `review_failed`・`implement_incomplete` なら、調査は `{"cause":"agent_report","phase","kind","error"}` を返し、ダイアログは止まった理由（`error`）と、「再開」でレビュー（または実装）からやり直すことを出す。

## 4. 受け入れ基準

- [x] `step_started` とステップ・担当の切り替わりで見出しが入る（テスト）
- [x] `review_failed` の調査で理由が出る（テスト）
- [x] 設計書と手動確認の手順に書かれている

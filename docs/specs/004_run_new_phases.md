# 004 機能追加のあとに新しいフェーズだけを実行する

## 1. 背景・目的

機能追加で `prompts/phases/` に新しいフェーズを足して設計をコミットしても、最新のランが全フェーズ完了なら段階が「完了」（`done`）のままになり、「run 開始」に進まない（`docs/design/02` §4.2 は `latest_run` の `completed` / `total` しか見ていない）。さらにランを始めると、`--resume` なら前のラン（完了済み）を再開して何もせずに終わり、`--resume` なしなら全フェーズを最初からやり直す。

reifu に `run --skip-completed` と `status --json` の `runner.pending_phases` を足す（reifu の `docs/specs/005_run_skip_completed.md`）。shikiban はこれを使い、新しいフェーズがあれば段階を「run 開始」にして、残りのフェーズだけを実行する。

**前提**: reifu 側の 005 が実装済みであること。実装したら `docs/reference/reifu_cli.md` を取り直す（人が行う）。

## 2. スコープ

| 区分 | 内容 |
| :---- | :---- |
| **In-Scope** | `StatusReport` の `runner.pending_phases` の読み取り。段階の判定の変更。ランの開始の引数に `--skip-completed` を足す。run の開始ダイアログの既定値 |
| **Out-of-Scope** | `--from` / `--phase` を選ぶ UI。reifu が古く `pending_phases` を返さない場合の、`reifu logs --json` などによる代わりの判定 |

## 3. 詳細仕様

### 3.1 `StatusReport`

* `runner.pending_phases: string[]` を読む。ないとき（古い reifu）は「不明」として扱い、今と同じ判定にする（`Option<Vec<String>>`）。

### 3.2 段階の判定（02 §4.2 の `ready` / `done` を変える）

* `latest_run.status = completed` かつ `latest_run.completed = latest_run.total` でも、`pending_phases` が空でなければ `ready` にする。次にやることは「run 開始」で、表示に未完了のフェーズの名前を出す（例: 「新しいフェーズ: 05_x_clipboard」）。
* `done` は「`latest_run` が全完了」かつ「`pending_phases` が空、または不明」のとき。
* ほかの行（`not_reifu`・`no_git`・`running`・`blocked`・`design_pending`・`uncommitted`）とその優先順は変えない。

### 3.3 ランの開始

* `core::reifu` の `run` の引数に `--skip-completed` を足す（`--resume` とは同時に組み立てられない。組み立て時にエラー）。
* run の開始ダイアログの「前回の続きから再開（--resume）」の既定値:
  * 最新のランが中断・失敗・停止（`latest_run.status` が `completed` 以外）なら、今と同じく `--resume` を既定で選ぶ。
  * 最新のランが全完了で `pending_phases` が空でなければ、`--resume` を外し、「完了済みのフェーズを飛ばす（--skip-completed）」を既定で選ぶ。
  * 最新のランがなければ、どちらも選ばない（今と同じ）。
* 「完了済みのフェーズを飛ばす」と「再開」は同時に選べない（片方を選ぶともう片方を外す）。
* `pending_phases` が不明（古い reifu）のときは「完了済みのフェーズを飛ばす」を出さない。

## 4. 受け入れ基準

- [x] `StatusReport` の解析: `pending_phases` あり・空配列・なし（古い reifu）
- [x] 段階: 全完了 + `pending_phases` あり → `ready`、全完了 + 空 → `done`、全完了 + 不明 → `done`。他の行の優先順は変わらない（`stage` の単体テストに追加）
- [x] `run` の引数: `--skip-completed` の組み立て、`--resume` との同時指定の拒否
- [x] fake-reifu に `pending_phases` ありの `status` シナリオと、`--skip-completed` を受け取るシナリオを足し、結合テストで引数が渡ることを確かめる
- [x] UI: 開始ダイアログの既定値（3.3 の 3 通り）と、2 つの選択肢が排他になること（vitest）
- [x] `docs/design/02`（§2.3 reifu の出力・§4.2 段階）と `03` を更新している
- [ ] 手動確認: `e2e-a`（01〜04 完了・05 追加済み）で段階が「run 開始」になり、「新しいフェーズ: 05_x_clipboard」と出る。run を始めると 05 だけが実行され、終わると段階が「機能追加を始める」になる

# 014_gate_and_timeout — ステップの制限時間を選べるようにし、時間切れ・ゲートの失敗を見分ける（reifu 017）

## 1. 背景・目的

reifu 017 で次が入った。

* `workflow.step_timeout`: エージェントの 1 回の呼び出しの制限時間（プリセットの既定は 30m・ts-web 45m・ts-electron 60m）。`reifu run --timeout` で上書きでき、時間切れで止まったフェーズは `failure_kind: "timeout"` と `timeout` を残す。
* ゲート（`workflow.gate_steps`）: 実装・レビューのあと、コミットの前に reifu がサンドボックスの外で動かす検査。直しきれなければ `failure_kind: "gate_failed"`・`gate_command`・`gate_attempts` を残す。承認されていないゲートでは `reifu run` が始まらない。

shikiban はこれまで `--timeout` を渡さず、時間切れもゲートの失敗も「原因が分からない」として扱っていた。大きなフェーズが時間切れで止まったとき、GUI から時間を延ばして続けられるようにし、ゲートの状態を分かるようにする。

## 2. スコープ

### In-Scope
* ランのダイアログで制限時間を選ぶ（プリセットの既定・60 分・90 分・2 時間）
* 「原因を調べる」で時間切れを見分け、時間を延ばして同じところから再開する
* 「原因を調べる」でゲートの失敗を見分けて説明する
* 承認されていないゲートでは、ランを始める前に理由を出す
* 進み具合にゲートの手順を分かる名前で出す

### Out-of-Scope
* 無制限（`--timeout 0`）を GUI から選ぶこと（CLI では使える）
* ゲートの承認を GUI から行うこと（サンドボックスの外で動くコマンドなので、人がターミナルで `reifu gate` を見て `reifu gate approve` する）
* ゲートのコマンドを GUI で編集すること

## 3. 詳細仕様

### 3.1 制限時間の選択

* ランのダイアログに「1 回の制限時間」の選択を足す: 「プリセットの既定」（`.reifu.jsonc` の `workflow.step_timeout`、なければ 30 分）・「60 分」・「90 分」・「2 時間」。既定は「プリセットの既定」で、選んだ値は覚えない。
* core の `RunOptions` に `timeout_minutes`（`null` か 60・90・120）を足し、値があれば `reifu run` に `--timeout <N>m` を渡す。ほかの値は `UnsafeArgument` で断る。

### 3.2 時間切れの調査と再開

* 止まったフェーズの `failure_kind` が `timeout` なら、「原因を調べる」は `cause: "timeout"`（`recovery`・`timeout`）を返す。利用の上限の次、秘密情報の前に調べる。
* ダイアログは「1 回の制限時間（30m0s）を超えたので止まりました。フェーズが大きいときは、時間を延ばして同じところから続けられます」と出し、「60 分に延ばして再開」「90 分に延ばして再開」「2 時間に延ばして再開」を並べる（今の制限時間以下の選択肢は出さない。どれも出せないときは、フェーズを分けるよう案内する）。エージェントには自動で調べさせない。
* 再開は `RunRecovery` に `timeout_minutes` を付けて送る。バックエンドはネットワークの設定も Codex の信頼も変えず、`--resume --allow-dirty --timeout <N>m` で始める。ランやフェーズが調べたときと変わっていれば、今と同じく断る。

### 3.3 ゲートの失敗の調査

* `failure_kind` が `gate_failed` なら、`cause: "gate_failed"`（`phase`・`command`・`attempts`）を返す。
* ダイアログは「コミット前の検査（`npm run test:e2e`）が、N 回直させても通りませんでした。変更はコミットせずに残っています。ログを見て直してから「再開」を押すと、検査からやり直します」と出す。エージェントには自動で調べさせない（ボタンからは調べさせられる）。

### 3.4 承認されていないゲート

* core の `StatusReport` に `gate`（`gate`・`approved`・`approved_at`・`is_approved`）を足す。
* `reifu_run_start` は始める前に `status` を見て、ゲートが承認されていなければ `ReifuFailed` で断る: 「コミット前の検査（ゲート）のコマンドが承認されていません（`npm run test:e2e`）。ターミナルで `reifu gate` で中身を確かめ、`reifu gate approve` を実行してください」。

### 3.5 進み具合

* core の `RunEvent` に `gate_command`・`attempt` を足し、進み具合（`RunUpdate.progress`）に `gate_command`・`gate_attempt` を持つ。
* 手順の表示: `implement_gate` / `review_gate` は「コミット前の検査（`<command>`・N 回目）」、`implement_gate_fix` / `review_gate_fix` は「検査の直し」。ゲートの手順ではエージェントの名前を出さない（直しの手順では担当を出す）。

## 4. 受け入れ基準

- [x] ランのダイアログで制限時間を選べ、選んだときだけ `--timeout <N>m` が渡る。60・90・120 以外の値は断る。
- [x] 時間切れで止まったランで「原因を調べる」が時間切れと制限時間を示し、延ばして再開すると `--resume --allow-dirty --timeout <N>m` で始まる（ネットワークの設定と Codex の信頼は変わらない）。
- [x] ゲートの失敗で止まったランで「原因を調べる」がコマンドと回数を示す。
- [x] 承認されていないゲートでは、ランが始まらずに理由と `reifu gate approve` が示される。
- [x] 進み具合にゲートの手順がコマンドと回数付きで出て、エージェントの名前が出ない。
- [x] `README.md`・`docs/design/02`・`03`・`docs/reference/reifu_cli.md`・`docs/manual/001_e2e_checklist.md` が更新されている。

## 5. 未確認のこと

* Surface の ts-electron のプロジェクトで、実際に時間切れ・ゲートの失敗から再開できるか（手動の確認表に足す）。

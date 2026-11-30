# 011_preset_after_phase0 — New では Phase 0 で決めることを勧め、設計のコミットでプリセットを切り替える

## 1. 背景・目的

2026-11-29 の Surface での手動確認で、New の「プリセット」で何を選べばよいか分からないことが分かった。作る時点では、まだ何を作るかが決まっていない。何を作るかは、Phase 0 で利用者と話して初めて決まる。

reifu 0.10.0（reifu の仕様書 014）で、次ができるようになる。
* `minimal` の Phase 0 で、エージェントが合うプリセットを勧め、`docs/design/01_project_overview.md` に `<!-- reifu:preset=<name> -->` を書く
* `reifu status --json` が `recommended_preset` を出す
* `reifu preset apply <name> [dir] [--json]` で、プリセットで決まるところ（許すコマンド・検査のコマンド・`AGENTS.md` の Development commands・`.gitignore` など）だけを切り替える

shikiban は、New で「Phase 0 で決める」を勧め、設計のコミットのときに切り替えを出す。

## 2. スコープ

### In-Scope
* New・「reifu を導入」のプリセットの選び方
* 設計のコミットのダイアログでのプリセットの切り替え
* `README.md`、設計書（`docs/design/02`・`03`）、`docs/manual/001_e2e_checklist.md`、`docs/reference/reifu_cli.md` の更新

### Out-of-Scope
* 設計のコミットのあと（ランを始めたあと）にプリセットを切り替える画面
* `minimal` で合うものがなかったとき（Python など）に、検査のコマンドを作ること

## 3. 詳細仕様

### 3.1 New・「reifu を導入」のプリセット

* プリセットの選択肢の一番上に「Phase 0 で決める（おすすめ）」を置く。中身は `minimal` で作る。`minimal` そのものは選択肢から外す（同じものが 2 つ並ばないように）。
* ほかの選択肢には、名前のあとに短い説明を付ける（例: `ts-electron — TypeScript の Windows アプリ（Electron）`。説明は shikiban に持つ。組み込み以外のプリセットは名前だけ）。
* 「Phase 0 で決める」を選んでいるときは、選択肢の下に「何を作るかを Phase 0 で話したあと、設計のコミットのときに合うプリセットへ切り替えます」と出す。
* 既定は「Phase 0 で決める」。前回選んだもの（`new_defaults.preset`）があればそれ。011 より前に保存された値（多くは既定の `rust-cli` で、利用者が選んだものではない）は「Phase 0 で決める」として扱う。区別のため、011 からは保存のときに `new_defaults.preset_chosen: true` を一緒に書き、これがない値は使わない。
* 「このプリセットのランには … が要ります」の警告（008）は、「Phase 0 で決める」では出さない。

### 3.2 設計のコミットでの切り替え

* 設計のコミットのダイアログを開いたら、`reifu status --json` の `recommended_preset` と今のプリセットを比べる。
* `recommended_preset` があり、今と違い、`reifu preset list` にあるときは、変更の一覧の上に次を出す。
  > Phase 0 で決めたプリセット: **ts-electron — TypeScript の Windows アプリ（Electron）**（今は minimal）
  > [x] プリセットを ts-electron に切り替えてからコミットする
  * チェックは既定で入れる。
  * チェックが入っているときの「コミット」は、まず `reifu preset apply <name> --json` を呼ぶ。成功したら、変更の一覧を取り直して出し直し、「プリセットを切り替えました。変わったファイルを確かめて、もう一度「コミット」を押してください」と出す（2 回目の「コミット」でコミットする）。`skipped` があれば「直してあったので書き換えなかったファイル: …」と出す。
  * 書き換えのあとの sync が止まったとき（`synced: false`）は、「設定は切り替えましたが、sync が止まりました。reifu の画面で同期を確かめてください」と出し、一覧は取り直す。
  * 失敗したら、reifu のメッセージを出してコミットはしない。チェックを外せば、切り替えずにコミットできる。
* 切り替えたあと、新しいプリセットのランに要るツールが入っていなければ、008 と同じ警告（「このプリセットのランには … が要ります」「セットアップを開く」）をダイアログに出す。
* `recommended_preset` が `minimal`・今と同じ・ないとき、古い reifu のときは何も出さない。
* 種類の表示（009 §3.4）は、切り替えたあと新しいプリセットで出す（状態を取り直す）。

### 3.3 reifu の最低バージョン

* 最低バージョンは `0.10.0` のまま。`recommended_preset` と `preset apply` は 0.10.0 にある。

## 4. 受け入れ基準

- [x] New・「reifu を導入」の一番上に「Phase 0 で決める（おすすめ）」があり、`minimal` で作る。`minimal` は 2 つ並ばない。組み込みのプリセットに説明が付く（UI のテスト）
- [x] 利用者が選んでいない既定の `rust-cli` は「Phase 0 で決める」になり、利用者が選んだものは次も選ばれる
- [x] 「Phase 0 で決める」では、ツールの警告が出ない
- [x] 設計のコミットで、`recommended_preset` が今と違うときだけ切り替えのチェックが出る。チェックありの「コミット」で `reifu preset apply` を呼び、一覧を取り直し、2 回目でコミットする。失敗したらコミットしない。チェックなしなら切り替えずにコミットする（偽の reifu のテストと UI のテスト）
- [x] 切り替えたあとに要るツールがなければ警告が出る
- [x] 005〜010 の既存のテストが通る
- [x] `README.md`・設計書・`docs/manual/001_e2e_checklist.md`・`docs/reference/reifu_cli.md` に書かれている（手動確認: 「Phase 0 で決める」で New → Phase 0 で TS Electron に決める → 設計のコミットで切り替え → ランで `npm install` まで進む）

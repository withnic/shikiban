# 016_project_commands — 作ったプログラムを起動する・インストーラーを作る

## 1. 背景・目的

shikiban には、エージェントを起動するボタンとエディターで開くボタンはあるが、ランで作ったプログラムを動かすボタンがない。動かして確かめるには、ターミナルを開いて `npm run dev` などを打つしかない。

reifu の `.reifu.jsonc` の `workflow.commands` には、プリセットが決めたコマンドがある（`Run` は開発用の起動。reifu 019 で `ts-electron` に `Start`（`npm start`）を足し、`Package`（`npm run package`）は electron-builder の NSIS のインストーラーを作る）。これをプロジェクトの画面のボタンにする。

## 2. スコープ

### In-Scope
* プロジェクトの画面に「起動」「開発者モードで起動」「インストーラーを作る」のボタン
* `.reifu.jsonc` の `workflow.commands` の `Start`・`Run`・`Package` を読む（`workflow.require_files` がないときは押せない）
* 外部ターミナルで動かし、終わってもターミナルを残す
* README・設計書・手動確認の手順の更新

### Out-of-Scope
* shikiban の中でのログの表示や、止めるボタン（ターミナルを閉じれば止まる）
* ほかの step（`Test`・`Build` など）のボタン
* できたインストーラーを開く・実行するボタン

## 3. 詳細仕様

### 3.1 読むコマンド

* `project_commands(project)` は、選択中のプロジェクトの `.reifu.jsonc`（JSONC）の `workflow.commands` から、`step` が `Start`・`Run`・`Package` のものを、この順で返す。同じ step が 2 つあれば最初のもの。`.reifu.jsonc` がない・読めない・プロジェクトの外を指すときは空。
* 返すもの: `{ step: "start" | "run" | "package", label, command, ready, reason }`。
  * `label`: `Start` は「起動」。`Run` は、`Start` があれば「開発者モードで起動」、なければ「起動」。`Package` は「インストーラーを作る」。
  * `command`: `.reifu.jsonc` の `run` の文字列（ボタンの説明に出す）。
  * `ready` が偽のときの `reason`:
    * `workflow.require_files` のどれかがない: 「まだ package.json がありません（ランで作られます）」
    * コマンドに使えない文字がある: 「このコマンドは shikiban から動かせません: <command>」。使えるのは英数字と `. _ : / = @ + -` を空白で区切ったものだけ（32 語まで、200 文字まで）。

### 3.2 動かす

* `run_project_command(project, step)` は UI からコマンドの文字列を受け取らず、step だけを受け取って `.reifu.jsonc` を読み直す。`ready` でなければ断る。
* 最初の語を `PATH` / `PATHEXT` で解決し（`npm` は `npm.cmd`）、`cmd.exe /d /k <解決したパス> <残りの語>` をプロジェクトを作業ディレクトリにして、エージェントと同じ方法（設定の `launcher`。Windows Terminal なら新しいタブ、タイトルは「<プロジェクト名>: 起動」など）で起動する。`/k` なので、終わってもターミナルが残り、ログやエラーが読める。
* 起動したら「npm start をターミナルで動かしました」を出す。見つからないときは、エージェントと同じエラー（`command_not_found`）を出す。

### 3.3 UI

* プロジェクトの画面の、エディターで開くボタンの近くに、返ってきた順にボタンを並べる。ボタンの説明（`title`）に `command` を出し、押せないときは `reason` を出す。コマンドがなければ何も出さない。
* プロジェクトを選んだとき・段階を読み直したとき（ランの後など）に読み直す。

## 4. 受け入れ基準

- [ ] `Start`・`Run`・`Package` がこの順で返り、ラベルが §3.1 のとおり（`Start` がないと `Run` は「起動」）。ほかの step と 2 つ目の同じ step は返らない
- [ ] `require_files` がない・使えない文字があるときは押せず、理由が出る。`.reifu.jsonc` がない・壊れている・プロジェクトの外を指すときは何も出ない
- [ ] 動かすときは step だけを受け取り、`cmd.exe /d /k <解決したパス> …` をプロジェクトで、Windows Terminal のタブかコンソールで起動する。押せないものは断る
- [ ] プロジェクトの画面にボタンが出て、押すと起動し、結果が出る
- [ ] README・設計書・手動確認の手順に書かれている

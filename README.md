# shikiban（式盤）

![shikiban（式盤）— reifu のプロジェクトを、ひとつの盤で動かす](docs/assets/banner.jpg)

shikiban は、reifu のプロジェクト作成、設計の対話、コミット、実装とレビューを一つの画面から進める Windows 向けアプリです。プロジェクトの段階と、実装中のランの進み具合を表示します。

## インストール

### Quick Start

1. [shikiban の Releases](https://github.com/withnic/shikiban/releases) から最新のインストーラー（`shikiban_<版>_x64-setup.exe`）を取って実行します
   * インストーラーには署名がないため、Windows SmartScreen の警告が出ることがあります。「詳細情報」→「実行」で進めます
2. スタートメニューから shikiban を起動します
3. 必要なツールが足りなければ、セットアップ画面が自動で開きます。画面のボタンから次のものを入れます（すでに入っているものはスキップできます）
   * **必須**: Git for Windows（winget）、Git の名前とメールアドレス（`user.name` / `user.email`。GitHub の noreply アドレスでもかまいません）、reifu（[reifu の Releases](https://github.com/withnic/reifu/releases) から `checksums.txt` の SHA-256 を検証して `%LOCALAPPDATA%\Programs\reifu` に配置し、ユーザーの PATH に追加）、有効な AI エージェント 1 つ以上（Claude Code / Codex / Antigravity。Gemini は条件付きで表示）
   * **任意（使うプリセットに応じて）**: 作るアプリの検証（テスト・lint）に使うツール

     | ツール | 入るもの | 対応するプリセット |
     | --- | --- | --- |
     | Rust | rustup（stable・rustfmt・clippy）、Visual Studio Build Tools の C++ と Windows SDK（数 GB） | `rust-cli` |
     | Go | Go | `go-cli` |
     | Node.js | Node.js LTS | `ts-web`、`ts-electron` |
     | Windows Terminal | Windows Terminal（推奨） | 対話用 |

     `minimal` プリセットだけを使うなら追加のツールは要りません。shikiban 自体をビルドするためのツールも要りません。

Codex は Node.js の `npm.cmd install -g @openai/codex` で入ります。Codex の行に「先に Node.js を入れてください」と出たら、Node.js を入れて「再確認」します。

導入は 1 件ずつ進み、ほかの項目の「入れる」や「足りない必須の項目をまとめて入れる」で待ち行列に追加できます。「取り消す」は待機中の項目を外し、「中止」は導入中の項目を止めて待ち行列を空にします。導入中も「再確認」や「閉じる」が使え、メイン画面の進捗表示から開き直せます。経過時間と最後のログはセットアップ画面で確認できます。新しい Windows アカウントで winget を初めて使うと、パッケージ一覧の更新に数分かかることがあります。インストーラーが裏で動いている間は、その項目の導入を見送って行にプロセス名を表示します。インストーラーが終わってから「再確認」してください。

Git の名前とメールアドレスは、設定済みの行の「変更」から更新できます。設定はそのユーザーの全リポジトリに適用され、これから作るコミットに使われます。名前とメールアドレスはコミットに記録され、push すると公開されます。メールアドレスには `you@example.com` のような例示用アドレスや GitHub の noreply アドレスを使えます。

セットアップの Gemini 行は、空でない `GEMINI_API_KEY` または `GOOGLE_API_KEY` がある、Gemini CLI が見つかる、設定で Gemini が有効のいずれかの場合に、エージェントの最後に表示されます。行から導入すると設定でも有効になります。Google アカウントでログインする場合は Antigravity を使います。

### 使い始める前に

1. 入れた AI エージェントを一度起動してログインする（セットアップ画面の「ターミナルで起動」ボタンからそのまま起動できます。ログインしたかどうかは shikiban からは分かりません）
2. 「エディターで開く」を使うなら、エディター（Zed、VS Code、GoLand など）を入れる。PATH にないエディターも、よくあるインストール先なら shikiban が見つけます
3. あとからエージェントやプリセット用のツールを足したくなったときは、設定画面の「セットアップ」からいつでもセットアップ画面を開けます

### 手動で入れる場合

1. [Git for Windows](https://git-scm.com/download/win) を入れ、名前とメールアドレスを設定する

   ```powershell
   git config --global user.name "Your Name"
   git config --global user.email "you@example.com"
   ```

2. [reifu の Releases](https://github.com/withnic/reifu/releases) から `reifu_<版>_windows_amd64.zip` を取り、`reifu.exe` を PATH の通ったフォルダーに置く
3. 使う AI エージェントと、作るアプリのツール（上の表）を入れる
4. [shikiban の Releases](https://github.com/withnic/shikiban/releases) から `shikiban_<版>_x64-setup.exe` を取り、実行する

インストーラーには署名がないので、Windows SmartScreen の警告が出ることがあります。「詳細情報」→「実行」で進めます。

### 動作環境

- Windows 10 22H2 以降、または Windows 11（x64）
- Microsoft Edge WebView2 Runtime（Windows 11 は標準。なければインストーラーが入れます）
- Git for Windows（名前とメールアドレスを設定済み）と reifu
- 1 つ以上の AI エージェント（ログイン済み）と、作るアプリのツール。対話には Windows Terminal を推奨します（Windows 11 は標準）

## 使い方

画面は 3 つの列で構成されます（左: 全プロジェクトの一覧と状態、中央: 選んだプロジェクトの「進捗」と「仕様」、右: AI チャット）。それぞれ独立してスクロールでき、ウィンドウ幅が 1200px 未満では右の列が既定で畳まれ、開くと中央の上に重なります。右の列はヘッダーの「畳む」ボタンでいつでも畳めます。

1. 起動すると、左側に登録済みプロジェクトとワークスペースフォルダー直下の reifu プロジェクトが表示されます。bare 構成（`.bare` フォルダーを持つ `<hub>`）では `<hub>/*` と `<hub>/worktrees/*` のワークツリーが `<hub 名> / <フォルダー名>` として並びます。「フォルダーを追加」で既存フォルダーを登録でき、`<hub>` を選んだ場合は `main`（なければ `master`、なければ最初に見つかったワークツリー）を登録します。
   左の各行には段階・フェーズの進み・ステップ・担当 AI が文字で表示され、ターミナルで始めた `reifu run` / `feature` / `spec review` / `lessons extract` も表示されます。
2. 「New」で作る場所（ワークスペース）、名前、プリセットを指定し、作成内容を確認してから「作成」を押します。作る場所は前回の場所、設定の最初のワークスペースの順で選ばれます。「ほかのフォルダーを選ぶ…」で選んだ場所は、チェックを入れて作成が成功したときにワークスペースに足せます。reifu プロジェクトと Git リポジトリが作られます。既存のフォルダーに reifu を入れるには「reifu を導入」を使います。
   プリセットは、何を作るかが決まっていなければ「Phase 0 で決める（おすすめ）」のままにします（`minimal` で作ります）。Phase 0 でエージェントと話して決めたプリセットは、設計のコミットのときに切り替えられます。前回ほかのプリセットを選んだときは、それが選ばれます。
3. エージェントを選んで「Phase 0 開始」を押します。「Phase 0 を始める」で、要件のメモ・画面の画像・仕様書の PDF などの資料を「ファイルを選ぶ…」で添えられます（任意。20 個まで、1 つ 50 MB まで）。「始める」で資料を `docs/references/` にコピーしてから、外部ターミナルで、選択したエージェントがプロジェクトを作業ディレクトリとして起動し、設計用の最初の指示を受け取ります。`docs/references/` に資料があれば、最初の指示に「資料を読んでから質問する」が足されます。資料は設計のコミットの一覧に出るので、残したくないものはそこで外してください。
4. 設計が終わったら shikiban に戻り、「設計をコミット」でコミット対象とメッセージを確認します。Phase 0 で今と違うプリセット（例: `ts-electron`）に決めていれば、「プリセットを ts-electron に切り替えてからコミットする」が出ます（既定でチェックが入っています）。「コミット」を押すとまず `reifu preset apply` で切り替え、変わったファイルを一覧に出し直すので、確かめてからもう一度「コミット」を押します。切り替えたプリセットのランに要るツールがなければ、「セットアップを開く」が出ます。チェックを外せば、切り替えずにコミットします。
5. 「run 開始」で実装担当とレビュー担当を選びます。前回の続きから再開する場合は `--resume` を選びます。エージェントの利用枠が切れたときは、実装担当を替えて再開できます。実装担当を「別のレビュー担当」と同じものに替えると、レビュー担当は「実装担当と同じ」に切り替わります。押せないときは、その理由をボタンの上に表示します。reifu 0.20 からは完了済みフェーズを飛ばすのが既定です（フェーズを選んでやり直すときだけ `--force` を付けて実行します）。開始ダイアログは、開くたびに「レビューなし」が既定で選ばれています。レビューを行うときはその都度レビュー担当を選んでください。進捗とログは中央の「進捗」タブに表示され、別のプロジェクトに切り替えてもランは続きます。「中止」で停止できます（ターミナルで始めたランは「ターミナルで実行中」と表示され、中止ボタンは出ません）。
   中央の「仕様」タブでは `docs/specs/*.md` と `docs/design/*.md` を読み取り専用で閲覧できます。
6. 右の列の「AI チャット」では、選択中のプロジェクトについて `Claude` / `Antigravity` と画面内で会話できます（`Codex` のタブは現在「準備中」で、入力と送信は無効です）。Enter で送信、Shift+Enter で改行します（日本語変換確定の Enter では送信しません）。
   * **会話と履歴**: 会話は「プロジェクト × AI」ごとにメモリ上で保持され、プロジェクトを切り替えても会話と実行は継続します。shikiban 自体は会話の中身をファイルやログに保存しません（アプリを閉じると画面の履歴は消えます）。ただし、各 AI の CLI ツール自身が自分の履歴ファイルに会話を残すことがあります。「新しい会話」で会話のつながりをリセットできます。
   * **権限**: 既定は「相談だけ」（ファイルを変更しない）で、アプリを起動するたびに「相談だけ」に戻ります。「編集も許可」を選ぶと AI がプロジェクト内のファイルを変更できるため、入力欄の上に常に警告が出ます。そのプロジェクトでラン（ターミナルで始めたものを含む）が実行中の間は、「編集も許可」では送信できません（「相談だけ」なら送信できます）。
   * **停止・上限**: 応答中は「停止」でプロセスツリーごと停止します。1 回の応答は最大 30 分、入力は 20,000 文字まで、画面に残す履歴は 1 会話 200 件・1 件 200,000 文字までです。
7. 作ったプログラムは、プロジェクトの画面の「作ったプログラム」のボタンで動かせます。ボタンは `.reifu.jsonc` の `workflow.commands` から作り、`Start` は「起動」、`Run` は「開発者モードで起動」（`Start` がなければ「起動」）、`Package` は「インストーラーを作る」です。`ts-electron` では `npm start`・`npm run dev`・`npm run package`（electron-builder の NSIS で `release/` にインストーラーを作る。reifu 0.11.0 から）になります。外部ターミナルで動かし、終わってもターミナルが残るので、ログやできたファイルの場所を読めます。止めるときはアプリかターミナルを閉じます。`package.json` などのプリセットが要るファイルがまだなければ、押せません。インストーラーができていれば、隣の「フォルダーで開く」からエクスプローラーで最新のインストーラーを選択した状態で開けます（ビルドが終わって shikiban に戻ると自動で押せるようになります）。
   `ts-electron` のプロジェクトでは、「アイコン」に今のアプリのアイコン（`build/icon.png`）と大きさが出ます。「画像を選ぶ…」で PNG を選ぶと、正方形・256×256 から 4096×4096・10 MB までかを確かめてから `build/icon.png` を置き換えます（合わない画像は理由を出して何も変えません）。exe・インストーラー・開発中のウィンドウのアイコンは、次の起動とインストーラーの作成から変わります。
8. 完了後は「機能追加を始める」で次の設計を開始できます。基準ワークツリー（または単一ワークツリー）では「新しいワークツリーで始める」（bare 構成の既定）と「このフォルダーで始める」から選べます。同じリポジトリのワークツリーが 2 つ以上あると左の一覧に親子ツリーでまとまり、見出しは `実行中 n / プロジェクト m` と表示されます。基準でないワークツリーに未取り込みのコミットがあると、中央の列に「<基準ブランチ> にマージ」が出ます（push はしません。衝突時はファイル一覧と「AI に解消を頼む」が出ます）。マージ後や差のない基準でないワークツリーは「ワークツリーを片付ける」で確認ダイアログ（無視しているファイル一覧と `.env` の注意を表示。中身は読みません）を経て削除し、ローカルブランチも一緒に消せます（`--force` は使いません）。reifu パネルでは状態確認・同期・リンク修復ができ、「エディターで開く」やツリーのフォルダーの右クリックから作業を始められます。

## 設定

歯車からワークスペースフォルダー、ターミナルの起動先、実行ファイル、ツリーの表示、エージェントとエディターの有効・無効を変更できます。変更は保存時に反映されます。エージェントやエディターを追加したり、最初の指示を書き換えたりするには「設定ファイルを開く」を使い、編集後に「再読み込み」を押します。

設定ファイルは `%APPDATA%\shikiban\config.toml` です。省略した項目には内蔵の既定値が入ります。ファイルが壊れている場合は画面に理由が表示されます。ファイルを修正して再読み込みすると、画面から保存できるようになります。

```toml
version = 1

[general]
reifu_path = ""
git_path = ""
launcher = "windows_terminal"
workspace_dirs = [] # 例 ['C:\Users\me\projects']

[tree]
hidden = [".git", "node_modules", "target", ".reifu"]

[prompts]
phase0 = "Read prompts/phase0.md and follow the instructions in it."
add_feature = "Read prompts/add_feature.md and follow the instructions in it."

[[agents]]
id = "claude"
name = "Claude"
command = ["claude"]
prompt_args = ["{prompt}"]
enabled = true

[[editors]]
id = "cursor"
name = "Cursor"
command = ["cursor"]
enabled = true
```

| キー | 設定内容 |
| --- | --- |
| `version` | 設定の形式バージョン。現在は `1` |
| `general.reifu_path` / `general.git_path` | 実行ファイルのローカル絶対パス。空欄なら PATH |
| `general.launcher` | `windows_terminal` または `console`。Windows Terminal が見つからない場合もコンソールで起動 |
| `general.workspace_dirs` | 直下の reifu プロジェクト（および bare 構成の `<hub>` 内のワークツリー）を一覧に追加し、New の作る場所の候補にもなるフォルダーの絶対パス |
| `tree.hidden` | ツリーで非表示にする名前。完全一致で判定 |
| `prompts.phase0` / `prompts.add_feature` | Phase 0 と機能追加の対話に渡す最初の指示 |
| `[[agents]]` / `[[editors]]` | `id` は識別子、`name` は表示名、`command` は実行ファイルと固定引数の配列、`enabled` は有効・無効 |
| `agents.prompt_args` | `command` の後ろに付ける引数。`{prompt}` を最初の指示に置き換える。空配列なら指示なしの起動だけが可能 |

内蔵エージェントは Claude、Codex、Antigravity、Gemini の順です。Gemini は API キーで Gemini CLI を使う人向けで、既定では無効です。設定から有効にできます。内蔵エディターは Zed、VS Code、GoLand です。同じ `id` の定義を記述すると、その内蔵定義が置き換わります。別の `id` の定義は追加されます。上の Cursor の例では `cursor` が PATH に必要です。エディターのコマンドにはプロジェクトのパスが最後の引数として渡ります。

## 開発

ソースからビルドするときは、必要なツールを [`scripts/setup.ps1`](scripts/setup.ps1) でまとめて入れます。winget（Windows 11 には標準で入っています）を使い、すでに入っているものは飛ばします。

### 何も入っていない状態から

PowerShell を開いて、次の 1 行を実行します。ツールを入れたあと、`%USERPROFILE%\projects\shikiban` にクローンしてインストーラーまで作ります。

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/setup.ps1))) -Build
```

クローン先を変えるときは `-Dir C:\path\to\shikiban` を付けます。

### クローン済みの場合

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1          # ツールと依存の取得だけ
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1 -Build   # インストーラーも作る
```

### スクリプトが入れるもの

| ツール | 用途 | winget の ID |
| --- | --- | --- |
| Git for Windows | ソースの取得、プロジェクトの Git 操作 | `Git.Git` |
| Node.js LTS | UI のビルド（20.19 以降の 20 系、または 22.12 以降） | `OpenJS.NodeJS.LTS` |
| Rust（rustup、stable の MSVC ツールチェーン、rustfmt / clippy） | アプリ本体のビルド | `Rustlang.Rustup` |
| Visual Studio Build Tools 2022（C++ ビルドツールと Windows SDK） | Rust のリンク。数 GB あり時間がかかります。`-SkipBuildTools` で飛ばせます | `Microsoft.VisualStudio.2022.BuildTools` |
| Microsoft Edge WebView2 Runtime | 画面の表示（Windows 11 は標準で入っています） | `Microsoft.EdgeWebView2Runtime` |
| Windows Terminal | エージェントとの対話 | `Microsoft.WindowsTerminal` |
| Go | reifu のインストール | `GoLang.Go` |
| reifu | プロジェクトの作成・同期・ラン | `go install github.com/withnic/reifu/cmd/reifu@latest` |

そのあと `npm ci` と `cargo fetch` で依存を取得し、`-Build` を付けたときはローカル用の設定でインストーラーを作ります。

AI エージェント（Claude Code、Codex、Antigravity、Gemini CLI）とエディター（Zed、VS Code、GoLand）は入れません。使うものを各自で入れてください。PATH にないエディターも、よくあるインストール先なら shikiban が見つけます。

終わったら新しいターミナルを開いてください（更新された PATH を読み込むため）。

### 起動とビルド

エクスプローラーで [`build.bat`](build.bat) をダブルクリックすると、アプリ（`target\release\shikiban.exe`）とインストーラー（`target\release\bundle\nsis\shikiban_<版>_x64-setup.exe`）を作り、インストーラーを選んだ状態でフォルダーを開きます。コマンドで行うときは次のとおりです。

```powershell
npm run tauri dev     # 開発モードで起動
npm run tauri build -- --config src-tauri/tauri.local-build.json # ローカル用の NSIS インストーラー
```

初回のビルドでは、Tauri が NSIS などのバンドルツールを取得します。

### リリース

`src-tauri/tauri.conf.json` の `version` と同じタグ（例: `v0.1.0`）を push すると、GitHub Actions（[`.github/workflows/release.yml`](.github/workflows/release.yml)）が NSIS インストーラーをビルドし、Tauri 更新用の署名 `.sig`、`latest.json`、これらを含む `checksums.txt` と一緒に Releases に載せます。署名用の GitHub Secrets は CI のビルド時だけ使います。

版上げからタグの push までは `scripts\release.ps1` で行います。`main` で変更のない状態から実行すると、`Cargo.toml`・`package.json`・`src-tauri/tauri.conf.json` の版を上げ、`Cargo.lock`・`package-lock.json`・`THIRD_PARTY_LICENSES.md` を作り直してコミットし、タグを付けます。push の前に確認を求めます。

```powershell
powershell -ExecutionPolicy Bypass -File scripts\release.ps1          # 0.1.7 → 0.1.8
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 minor    # 0.1.7 → 0.2.0（major・0.2.0 のような指定もできる）
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -DryRun  # 何も変えずに、上げる版と前のタグからのコミットを出す
```

`-NoPush` を付けると、コミットとタグだけを作って push しません。

依存ライブラリを変えたら（`Cargo.lock` か `package-lock.json` が変わったら）、`scripts\third-party-licenses.ps1` で `THIRD_PARTY_LICENSES.md` を作り直してコミットしてください。古いままだとリリースのワークフローが止まります。初回は cargo-about を `target\tools` に入れます。

## 既知の制約

- Windows 専用です。UNC パス（`\\server\share` や `\\wsl$\...`）上のプロジェクトには対応していません。
- Phase 0 などの対話は外部ターミナルで行います。対話を終えたら shikiban に戻ると段階が更新されます。
- 実行中のランがあると終了確認が表示されます。終了を選ぶと全ランを中止し、最大 10 秒待ってから、残っている reifu プロセスを強制終了します。ランがなく AI チャットだけが実行中の場合は、確認を出さずにチャットの子プロセスを停止して終了します。

詳しい仕様と受け入れ状況は [MVP チェックリスト](docs/specs/001_initial_mvp.md) を参照してください。

## ライセンス

[MIT](LICENSE)。依存ライブラリはそれぞれのライセンスに従います。一覧と本文は [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) にあり、インストール先のフォルダーにも同梱されます。

## 止まったランと公開前のチェック

プロジェクト一覧と見出しに、Minimal、Go CLI、Rust CLI、TypeScript Web、TypeScript Electron などの種類を表示します。依存をダウンロードする種類でネットワークが無効なら、ランの開始前に設定を変えるか確かめます。「このまま始める」を選ぶと、そのプロジェクトでの確認はアプリの終了まで省略します。

停止・失敗時は「原因を調べる」を押します。ネットワークが原因と見られるときは、報告書を読んでから「ネットワークを許して続ける」を選べます。秘密情報の検出で止まったときは、伏せた値の一覧を確認して修正し、「再開」を選びます。エージェントへの調査指示は設定ファイルの `[prompts].investigate` で変更できます。

「公開前のチェック」は未 push のコミットを reifu で検査します。検出された場所と伏せた値を表示します。検出箇所は、push 前にコミットをやり直して履歴から取り除いてください。ネットワーク設定の切り替え・秘密情報の検査・Codex の信頼には reifu v0.10.0 以上が必要です。

エージェントが利用の上限に達して止まると、reifu が復帰する時刻を残します。shikiban は、エージェントを選ぶところに「上限中・あと 2:14、23:30 に復帰」のように残り時間を出し、復帰するまで run 開始で選べないようにします（1 日を超えるときは曜日付きの日時を出します）。「原因を調べる」でも上限と復帰する時刻を出すので、実装担当を変えて再開するか、復帰を待ってください。課金して上限をリセットしたときは「上限を解除」を押すと、すぐに選べるようになります。

reifu はエージェントの 1 回の呼び出しに制限時間をかけます（プリセットの既定は 30 分、TypeScript Web は 45 分、TypeScript Electron は 60 分）。run 開始の「1 回の制限時間」で 60 分・90 分・2 時間に延ばせます。時間切れで止まったときは「原因を調べる」で制限時間を出し、「90 分に延ばして再開」などで同じところから続けられます（ネットワークの設定は変えません）。2 時間でも足りないフェーズは、分けてください。

プロジェクトにコミット前の検査（ゲート。TypeScript Electron の `npm run test:e2e` など）があると、reifu が実装・レビューのあとに動かし、通らなければエージェントに直させます。進み具合には「コミット前の検査（npm run test:e2e・1 回目）」のように出ます。直しきれずに止まったときは、「原因を調べる」でコマンドと回数を出します。ゲートのコマンドはエージェントのサンドボックスの外で動くので、承認されていないとランを始めません。ターミナルで `reifu gate` で中身を確かめ、`reifu gate approve` を実行してください（New で作ったプロジェクトのプリセットのゲートは承認済みです）。

shikiban は起動したときと「再確認」のたびに、レジストリから PATH を読み直します（マシン → ユーザーの順。`%USERPROFILE%\.cargo\bin` と `%APPDATA%\npm` はあれば足します）。インストーラーの最後で起動したときのように、受け継いだ PATH が Node.js や Codex を入れる前の古いものでも、ラン・エージェント・ターミナルで見つかります。PATH の外のよくある場所で見つけたエージェント（`%LOCALAPPDATA%\agy\bin` など）は、そのフォルダーも PATH に足します。

Codex は、`~/.codex/config.toml` で信頼したプロジェクトでしか、プロジェクトの `.codex/` の設定と rules（`git push` などを止める決まり）を読みません。New でプロジェクトを作ったあとと、Codex でランを始める前に信頼していなければ、信頼するかを聞きます。「信頼する」で `reifu codex trust` を呼びます。「今はしない」を選ぶと、そのプロジェクトではアプリの終了まで聞きません。ネットワークの設定は reifu が Codex に直接渡すので、信頼しなくても効きます。

reifu 0.10.0 からは、Claude Code・Gemini CLI・Antigravity の信頼も確かめます（Claude Code は信頼していないフォルダーで `permissions.allow` を無視するので、プリセットが許すコマンドも承認待ちになります）。New のあとは Phase 0 で開くエージェントだけ、ランの前はそのランの実装担当とレビュー担当のうち、まだ信頼していないものを 1 つのダイアログでまとめて聞きます。「信頼する」で `reifu trust --agent …` を呼び、登録できなかったエージェントがあれば理由を出します（動いている Claude Code が設定を書き戻したときは「閉じてからやり直してください」）。「今はしない」はプロジェクトとエージェントの組ごとに覚えるので、担当が変わったら新しいエージェントだけ聞きます。Claude Code の未信頼で止まったランは、「原因を調べる」の「信頼して続ける」で登録して同じフェーズから再開できます。

サイドバーの見出しとウィンドウのタイトルに shikiban のバージョンを、その下に reifu のバージョンを出します（未導入・更新が必要も出ます）。設定画面の最後の「バージョン」には、両方のバージョンと reifu の場所をコピーできる形で出します。

## reifu と shikiban の更新

起動時に新しい版を確かめます。reifu はセットアップの「再確認」、shikiban は設定の「更新を確かめる」でも確認できます。「今回は見送る」はその版の知らせだけに適用されます。

reifu が v0.21.0 より古いと、画面上部とセットアップの reifu 行に「更新が必要」が出ます。「更新する」を押すと reifu の更新機能を使い、対応前の版では初回導入と同じ SHA-256 照合付きの取得で置き換えます。パッケージマネージャーで入れた reifu から更新方法が案内された場合は、案内に従って更新してください。

shikiban の「更新して再起動」はインストーラーの署名を検証してから実行します。ラン中やセットアップの導入中は、終わってから更新してください。

# shikiban（式盤）

shikiban は、reifu のプロジェクト作成、設計の対話、コミット、実装とレビューを一つの画面から進める Windows 向けアプリです。プロジェクトの段階と、実装中のランの進み具合を表示します。

## インストール

### Quick Start

PowerShell を開いて、次の 1 行を実行します。

```powershell
irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/install.ps1 | iex
```

[`scripts/install.ps1`](scripts/install.ps1) は、最初に次の 2 つを番号で聞きます（例: `1,2`）。

- 使う AI エージェント: Claude Code、Codex CLI、Gemini CLI、Antigravity CLI。最低 1 つ必要です
- 作るアプリの種類: reifu のプリセットが検証（テスト・lint）に使うツールを入れます

  | 選択 | 入るもの | 対応するプリセット |
  | --- | --- | --- |
  | Rust | rustup（stable・rustfmt・clippy）、Visual Studio Build Tools の C++ と Windows SDK（数 GB） | `rust-cli` |
  | Go | Go | `go-cli` |
  | Node.js | Node.js LTS | `ts-web`、`ts-electron` |

  `minimal` プリセットだけを使うなら選ばなくてかまいません。

そのあと次の順に進めます。すでに入っているもの・設定済みのものは飛ばします。

1. Git for Windows を winget で入れる。Git の名前とメールアドレス（`user.name` / `user.email`）が未設定なら聞いて設定する。コミットに使います（GitHub の noreply アドレスでかまいません）
2. reifu を [reifu の Releases](https://github.com/withnic/reifu/releases) から取り、`%LOCALAPPDATA%\Programs\reifu` に置いてユーザーの PATH に足す
3. 選んだ種類のツールを入れる
4. 選んだエージェントを入れる（Claude Code・Codex・Antigravity は winget、Gemini CLI は npm。Gemini を選ぶと Node.js も入ります）
5. [shikiban の Releases](https://github.com/withnic/shikiban/releases) から最新のインストーラーを取り、実行する

ダウンロードしたファイルは、Releases の `checksums.txt` と照らし合わせてから使います。shikiban 自体をビルドするためのツールは要りません。

質問なしで実行するときは、選択を引数で渡します（`-Agents` は `claude` / `codex` / `gemini` / `antigravity`、`-Toolchains` は `rust` / `go` / `node`）。

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/withnic/shikiban/main/scripts/install.ps1))) -Agents claude,codex -Toolchains rust -NoPrompt
```

### 使い始める前に

1. 新しいターミナルを開く（更新された PATH を読み込むため）
2. 入れたエージェントを一度ターミナルで起動し（`claude`、`codex`、`gemini`、`agy`）、ログインする。shikiban はログイン済みの状態で呼び出します
3. 「エディターで開く」を使うなら、エディター（Zed、VS Code、GoLand など）を入れる。PATH にないエディターも、よくあるインストール先なら shikiban が見つけます
4. スタートメニューから shikiban を起動する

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

1. 起動すると、左側に登録済みプロジェクトとワークスペースフォルダー直下の reifu プロジェクトが表示されます。「フォルダーを追加」で既存フォルダーも登録できます。
2. 「New」で親フォルダー、名前、プリセットを指定し、作成内容を確認してから「作成」を押します。reifu プロジェクトと Git リポジトリが作られます。既存のフォルダーに reifu を入れるには「reifu を導入」を使います。
3. エージェントを選んで「Phase 0 開始」を押します。外部ターミナルで、選択したエージェントがプロジェクトを作業ディレクトリとして起動し、設計用の最初の指示を受け取ります。
4. 設計が終わったら shikiban に戻り、「設計をコミット」でコミット対象とメッセージを確認します。
5. 「run 開始」で実装担当とレビュー担当を選びます。前回の続きから再開する場合は `--resume` を選びます。機能追加でフェーズを足したあとは「完了済みのフェーズを飛ばす」が選ばれ、新しいフェーズだけが実行されます。進捗とログはランのプロジェクトに表示され、別のプロジェクトに切り替えてもランは続きます。「中止」で停止できます。
6. 完了後は「機能追加を始める」で次の設計を開始できます。reifu パネルでは状態確認・同期・リンク修復ができ、「エディターで開く」やツリーのフォルダーの右クリックから作業を始められます。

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
| `general.workspace_dirs` | 直下の reifu プロジェクトを一覧に追加するフォルダーの絶対パス |
| `tree.hidden` | ツリーで非表示にする名前。完全一致で判定 |
| `prompts.phase0` / `prompts.add_feature` | Phase 0 と機能追加の対話に渡す最初の指示 |
| `[[agents]]` / `[[editors]]` | `id` は識別子、`name` は表示名、`command` は実行ファイルと固定引数の配列、`enabled` は有効・無効 |
| `agents.prompt_args` | `command` の後ろに付ける引数。`{prompt}` を最初の指示に置き換える。空配列なら指示なしの起動だけが可能 |

内蔵のエージェントは Claude、Codex、Gemini、Antigravity、エディターは Zed、VS Code、GoLand です。同じ `id` の定義を記述すると、その内蔵定義が置き換わります。別の `id` の定義は追加されます。上の Cursor の例では `cursor` が PATH に必要です。エディターのコマンドにはプロジェクトのパスが最後の引数として渡ります。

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

そのあと `npm ci` と `cargo fetch` で依存を取得し、`-Build` を付けたときは `npm run tauri build` を実行します。

AI エージェント（Claude Code、Codex、Gemini CLI、Antigravity）とエディター（Zed、VS Code、GoLand）は入れません。使うものを各自で入れてください。PATH にないエディターも、よくあるインストール先なら shikiban が見つけます。

終わったら新しいターミナルを開いてください（更新された PATH を読み込むため）。

### 起動とビルド

```powershell
npm run tauri dev     # 開発モードで起動
npm run tauri build   # target/release/bundle/nsis/ にインストーラーを作る
```

初回のビルドでは、Tauri が NSIS などのバンドルツールを取得します。

### リリース

`src-tauri/tauri.conf.json` の `version` と同じタグ（例: `v0.1.0`）を push すると、GitHub Actions（[`.github/workflows/release.yml`](.github/workflows/release.yml)）がインストーラーをビルドし、`checksums.txt` と一緒に Releases に載せます。`Cargo.toml` の `version` と `package.json` の `version` も合わせてください。

依存ライブラリを変えたら（`Cargo.lock` か `package-lock.json` が変わったら）、`scripts\third-party-licenses.ps1` で `THIRD_PARTY_LICENSES.md` を作り直してコミットしてください。古いままだとリリースのワークフローが止まります。初回は cargo-about を `target\tools` に入れます。

## 既知の制約

- Windows 専用です。UNC パス（`\\server\share` や `\\wsl$\...`）上のプロジェクトには対応していません。
- Phase 0 などの対話は外部ターミナルで行います。対話を終えたら shikiban に戻ると段階が更新されます。
- 実行中のランがあると終了確認が表示されます。終了を選ぶと全ランを中止し、最大 10 秒待ってから、残っている reifu プロセスを強制終了します。

詳しい仕様と受け入れ状況は [MVP チェックリスト](docs/specs/001_initial_mvp.md) を参照してください。

## ライセンス

[MIT](LICENSE)。依存ライブラリはそれぞれのライセンスに従います。一覧と本文は [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) にあり、インストール先のフォルダーにも同梱されます。

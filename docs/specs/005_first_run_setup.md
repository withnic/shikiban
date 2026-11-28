# 005 初回起動時のセットアップ

## 1. 背景・目的

shikiban のインストーラー（NSIS）が入れるのは shikiban 本体だけで、アプリ開発を始めるには、ほかに次のものが要る。

* Git
* Git の名前とメールアドレス（`user.name` / `user.email`）
* reifu
* 1 つ以上の AI エージェント
* 作るアプリの言語のツール（reifu のプリセットが検証に使う）

今は `scripts/install.ps1` を PowerShell に貼って入れる形になっている。だが、`.ps1` はダブルクリックしても実行されず（既定ではメモ帳で開く）、慣れていない人には難しい。また、後から足りなくなったとき（エージェントを増やした・別のプリセットを使い始めた）には気づけない。

本機能では、shikiban の中に「セットアップ」画面を作る。足りないものを確かめて並べ、ボタンで入れられるようにする。使う人は**インストーラーを実行するだけ**で始められるようになる。`scripts/install.ps1` はこれで要らなくなるので消す。

## 2. スコープ

| 区分 | 内容 |
| :---- | :---- |
| **In-Scope** | §3.2 の項目の確認。winget・reifu の Releases・npm による導入（§3.4）。Git の名前とメールアドレスの設定。導入後の `PATH` の取り直し。起動時に必須の項目が欠けていればセットアップ画面を開くこと。設定画面と案内のバナーから開くこと。New・導入のプレビューで、選んだプリセットのツールがないときの警告。エージェントをログインのために起動するボタン。README の Quick Start の書き換えと `scripts/install.ps1` の削除 |
| **Out-of-Scope** | エディターの導入（003 の一覧で見つかっているかだけ示す）。ツールの更新・アンインストール。版の確認（Node.js や reifu が古いかどうか）。エージェントがログイン済みかの判定。winget 自体（App Installer）の導入。設定ファイルで定義した独自のエージェントの導入。macOS / Linux。社内プロキシの設定 |

## 3. 詳細仕様

### 3.1 画面を開くとき

* 起動時に §3.2 の**必須**の項目を確かめ、1 つでも欠けていればセットアップ画面を開く。
* 閉じると、次に起動するまで自動では開かない（閉じたことは保存しない）。
* 必須が欠けている間は、プロジェクトの画面の上に案内のバナー（「セットアップが終わっていません」と「開く」ボタン）を出す。
* 設定画面に「セットアップ」ボタンを置き、いつでも開けるようにする。

### 3.2 確かめる項目

| 項目 | 区分 | 確かめ方 | 入れ方 |
| :---- | :---- | :---- | :---- |
| Git | 必須 | 003 の解決（設定の `git_path` → `PATH` → 既知の場所） | winget `Git.Git` |
| Git の名前・メールアドレス | 必須 | `git config --global --get user.name` / `user.email` が空でない | 画面の入力欄から `git config --global` で設定（§3.5） |
| reifu | 必須 | 003 の解決 | reifu の GitHub Releases から取得（§3.6） |
| AI エージェント | 必須（有効なもののうち 1 つ以上が見つかる） | 003 の解決。内蔵の 4 つを 1 行ずつ出す | Claude Code: winget `Anthropic.ClaudeCode`、Codex: winget `OpenAI.Codex`、Antigravity: winget `Google.AntigravityCLI`、Gemini: `npm install -g @google/gemini-cli`（npm がなければボタンを無効にし、「先に Node.js を入れてください」と出す） |
| Rust（`rust-cli`） | 任意 | `cargo` と `rustup` が解決でき、vswhere で MSVC の C++ ツール（`Microsoft.VisualStudio.Component.VC.Tools.x86.x64`）が見つかる | winget `Rustlang.Rustup` のあと `rustup toolchain install stable --profile minimal -c rustfmt -c clippy`、MSVC がなければ winget `Microsoft.VisualStudio.2022.BuildTools`（§3.4 の override 付き） |
| Go（`go-cli`） | 任意 | `go` が解決できる | winget `GoLang.Go` |
| Node.js（`ts-web` / `ts-electron`） | 任意 | `node` と `npm` が解決できる | winget `OpenJS.NodeJS.LTS` |
| Windows Terminal | 任意 | `wt.exe` が解決できる | winget `Microsoft.WindowsTerminal` |

* 任意の項目は「使うプリセットに応じて」の見出しの下にまとめ、どのプリセットで要るかを書く。`minimal` は何も要らないことも書く。
* 各行の状態は `ok`（見つかった・設定済み）/ `missing`（ない）/ `installing`（導入中）/ `failed`（導入に失敗。理由を出す）/ `unavailable`（入れ方がない。理由を出す）。見つかった行には場所を出す。
* `cargo` / `rustup` / `go` / `node` / `npm` / `wt` は、003 の既知の場所の表に足す。
  * `cargo` / `rustup`: `%USERPROFILE%\.cargo\bin\<名前>.exe`
  * `go`: `%ProgramFiles%\Go\bin\go.exe`
  * `node`: `%ProgramFiles%\nodejs\node.exe`、`npm`: `%ProgramFiles%\nodejs\npm.cmd`
  * `wt`: `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`
  * `reifu`: §3.6 の導入先 `%LOCALAPPDATA%\Programs\reifu\reifu.exe` を、`%USERPROFILE%\go\bin\reifu.exe` の前に足す
* 「再確認」ボタンで全項目を確かめ直す（実行中は無効）。

### 3.3 導入の進め方

* 「入れる」ボタンは行ごとに置き、加えて「足りない必須の項目をまとめて入れる」ボタンを置く。まとめて入れるときは表の上から順に 1 つずつ実行する。
* 導入は一度に 1 つだけ。実行中はほかの「入れる」を無効にし、「中止」ボタンを出す。中止は子プロセスを終わらせる（winget が起動したインストーラーは止まらないことがある、と出す）。
* 子プロセスの出力は、画面のログ欄に行単位で流す（直近 500 行まで）。
* 導入が終わるたびに §3.7 の `PATH` の取り直しをしてから、その行を確かめ直す。成功の終了コードで終わってもコマンドが見つからなければ `failed` にし、「新しくサインインし直すと見つかることがあります」と出す。
* winget のインストーラーが管理者の権限を求めると、Windows の確認の画面が出る（shikiban は昇格しない）。画面に、そのことを先に書いておく。
* 上限時間は 60 分（Build Tools は数 GB あり時間がかかる）。

### 3.4 winget

* `winget` を 003 の解決で探す（`%LOCALAPPDATA%\Microsoft\WindowsApps\winget.exe` を既知の場所に足す）。見つからなければ winget を使う行を `unavailable` にし、「Microsoft Store から『アプリ インストーラー』を入れてください」と出す。
* 引数は固定: `install --id <ID> --exact --source winget --accept-package-agreements --accept-source-agreements --disable-interactivity`。ID は §3.2 の表の定数だけで、UI からは項目の種類だけを受け取る（任意の ID を渡させない）。
* 終了コード `0` と `-1978335189`（`0x8A15002B`、入っていて更新もない）は成功として扱う。
* Build Tools だけは `--override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` を足す。

### 3.5 Git の名前とメールアドレス

* 入力欄 2 つと「設定」ボタン。メールアドレスの欄に「GitHub の noreply アドレスでもかまいません」と添える。
* 検証: 前後の空白を除いて 1〜200 文字、改行・NUL を含まない。メールアドレスは `@` を 1 つだけ含み、その前後が空でない。
* `git config --global user.name <値>` / `git config --global user.email <値>` を、003 で解決した Git で配列の引数として実行する（シェルを使わない）。
* すでに設定されていれば、値を出して入力欄は出さない（書き換えはしない）。

### 3.6 reifu の取得

* `https://api.github.com/repos/withnic/reifu/releases/latest` を読み、`reifu_<版>_windows_<arch>.zip`（`arch` は `amd64` / `arm64`）と `checksums.txt` を取る。
* 通信は Rust 側だけで行う（UI の CSP は変えない）。HTTPS だけ。接続先とリダイレクト先は `api.github.com` / `github.com` / `objects.githubusercontent.com` / `release-assets.githubusercontent.com` に限る。それ以外へのリダイレクトは失敗にする。
* `checksums.txt` の SHA-256 と照らし合わせ、合わなければ何も置かずに失敗にする。`checksums.txt` がない・項目がないときも失敗にする。
* zip の中の `reifu.exe` だけを取り出す（ほかのファイルは無視。`..` や絶対パスを含む項目は失敗にする）。展開の上限は 100 MB。
* 置き場所は `%LOCALAPPDATA%\Programs\reifu\reifu.exe`。一時ファイルに書いてから置き換える。
* 置き場所をユーザーの `PATH`（`HKCU\Environment` の `Path`）の末尾に足す（すでにあれば足さない）。エージェントのフックが `reifu hook verify` を呼ぶため、shikiban の外からも見つかる必要がある。足したら `WM_SETTINGCHANGE`（`Environment`）を送る。値の種類（`REG_EXPAND_SZ` / `REG_SZ`）は元のまま保つ。
* 上限時間はダウンロード全体で 5 分。

### 3.7 `PATH` の取り直し

* 導入のあと、`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment` と `HKCU\Environment` の `Path` を読み（`%VAR%` を展開）、マシン → ユーザーの順につないで shikiban のプロセスの `PATH` を置き換える。これで、そのあと起動するエージェントや reifu も新しい `PATH` を受け継ぐ。
* `%USERPROFILE%\.cargo\bin` と `%APPDATA%\npm` は、存在すれば `PATH` になくても足す（rustup と npm がレジストリの更新を遅らせることがあるため）。

### 3.8 エージェントのログイン

* 見つかったエージェントの行に「ターミナルで起動」ボタンを置く。最初の指示なしで、`%USERPROFILE%` を作業ディレクトリとして、今の起動先（Windows Terminal / コンソール）で起動する。
* 画面に「入れたあと一度起動してログインしてください。ログインしたかどうかは shikiban からは分かりません」と出す。
* 作業ディレクトリはプロジェクトの内側である、という今の決まりの例外になる。例外はこのボタンだけで、場所は `%USERPROFILE%` に固定し、UI からパスを受け取らない。

### 3.9 New・導入での警告

* New・「reifu を導入」のプレビューで、選んだプリセットに要るツール（§3.2 の任意の項目）がなければ、「このプリセットのランには <ツール> が要ります」と警告し、「セットアップを開く」ボタンを出す。作成は止めない。
* 表にないプリセット（独自のもの）は何も出さない。

### 3.10 README と `scripts/install.ps1`

* README の Quick Start を「Releases からインストーラーを取って実行 → 起動するとセットアップ画面が開く」に書き換える。「使い始める前に」も合わせて直す（エージェントのログイン・エディター）。
* `scripts/install.ps1` を消す。README の手動の手順は残す。
* `scripts/setup.ps1`（開発用）は変えない。

### 3.11 セキュリティ

* 外から入ってくる値で決まるのは、Git の名前とメールアドレスだけ。ほかのコマンドと引数は固定で、UI からは項目の種類だけを受け取る。
* shikiban がファイルを書くのは、今の設定ディレクトリに加えて `%LOCALAPPDATA%\Programs\reifu\` と `HKCU\Environment` の `Path` だけ。どちらも、ユーザーが「入れる」を押したときだけ書く。Git の設定（`~/.gitconfig`）は Git に書かせる。
* ダウンロードしたものは、検証が済むまで実行もせず、置き場所にも置かない。

## 4. 受け入れ基準

- [ ] 項目の判定: 各項目の `ok` / `missing` / `unavailable` が、解決の結果・`git config` の出力・vswhere の結果から正しく決まる（単体テスト。子プロセスとファイルシステムは差し替える）
- [ ] 必須の判定: 必須が欠けているかどうかと、エージェントは有効なもののうち 1 つ見つかれば足りること
- [ ] winget の引数: 固定の引数と ID の組み立て、Build Tools の override、成功として扱う終了コード
- [ ] Git の名前・メールアドレスの検証（空・201 文字・改行・`@` なし・`@` が 2 つ）と、`git config --global` の引数の組み立て
- [ ] reifu の取得: リリースの JSON からの選択（arch 別）、チェックサムの不一致・`checksums.txt` なし・項目なしで失敗、zip の `..` や絶対パスの項目で失敗、`reifu.exe` だけを取り出す、許可していないホストへのリダイレクトを拒否（単体テスト。通信はテストで差し替え、本物の GitHub に繋がない）
- [ ] ユーザーの `PATH` への追加: 既にあれば足さない、末尾の `;` の扱い、値の種類を保つ（レジストリは差し替え）
- [ ] `PATH` の取り直し: マシン → ユーザーの順・`%VAR%` の展開・`.cargo\bin` と `%APPDATA%\npm` の追加
- [ ] 導入の流れ: 一度に 1 つ、中止、導入後に確かめ直す、成功で終わっても見つからなければ `failed`（結合テスト。偽の winget を使い、本物の winget を起動しない）
- [ ] 既知の場所の表に `cargo` / `rustup` / `go` / `node` / `npm` / `wt` / `winget` / `%LOCALAPPDATA%\Programs\reifu\reifu.exe` が足されている
- [ ] 起動時に必須が欠けていればセットアップ画面が開き、閉じると開かない。欠けている間はバナーが出る（vitest）
- [ ] 画面: 行の状態の表示、導入中の無効化と中止、ログ欄の 500 行の上限、Gemini の行で npm がないときの無効化（vitest）
- [ ] New・導入のプレビューで、プリセットのツールがないときに警告と「セットアップを開く」が出る（vitest）
- [ ] 「ターミナルで起動」は `%USERPROFILE%` を作業ディレクトリにし、最初の指示を渡さない
- [ ] README の Quick Start が §3.10 のとおりで、`scripts/install.ps1` が消えている
- [ ] `docs/design/01`（ワークフロー）・`02`（§1 の規則・§5.2 のエラー）・`03`（コンポーネント・IPC・§4 セキュリティ境界・ADR）を更新している
- [ ] 手動確認: 開発用のツールが入っていない Windows（新しく作ったローカルのユーザーアカウントか VM。Windows サンドボックスには winget がないので使えない）に Releases のインストーラーだけを入れて起動し、セットアップ画面から Git・名前とメールアドレス・reifu・エージェント 1 つ・Rust を入れる。そのまま New → Phase 0 → 設計のコミット → ランまで進められる

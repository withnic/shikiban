# 03_architecture — shikiban

> 記入ガイド: 常に最新のシステム構成・依存ルール・セキュリティ境界・設計判断（ADR メモ）を保つ正本。

## 1. 技術スタック・前提

* **プリセット**: `rust-cli`（reifu 側の管理。workflow は Tauri と UI に合わせて Phase 1 で調整する。スタックは以下のとおり）
* **言語 / ランタイム**: Rust（stable、edition 2021）＋ Tauri 2。UI は TypeScript ＋ Vite（UI フレームワークなし）。Node.js 20.19 以降の 20 系または 22.12 以降。
* **OS**: Windows 10 22H2 以降 / Windows 11（x64）。WebView2 ランタイム。実行時に使う外部コマンド: `reifu.exe`、`git.exe`、`wt.exe`（なければコンソール）、各エージェントとエディター。
* **主なクレート**: `tauri`、`tauri-plugin-single-instance`、`tauri-plugin-dialog`、`serde` / `serde_json` / `toml`、`dunce`、`thiserror`、`windows-sys`（`CREATE_NO_WINDOW`・`WM_SETTINGCHANGE`・App Execution Alias 検査用）、`ureq` / `sha2` / `zip` / `winreg`（セットアップの reifu 取得・SHA-256 検証・展開・`PATH` 読み書き用）。テスト用に `tempfile`、`junction`。
* **リンター / フォーマッター**: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`npm run typecheck`（`tsc --noEmit`）。
* **データストア / 外部連携**: ローカルファイル（`%APPDATA%\shikiban\config.toml` / `state.json`）およびセットアップ導入時の `%LOCALAPPDATA%\Programs\reifu\reifu.exe`・`HKCU\Environment` の `Path`。プロジェクトへの書き込みは reifu と Git を通してだけ行う。
* **テストフレームワーク**: `cargo test`（Rust）、`vitest`（UI の純粋なロジック）。
* **依存のバージョン**: 追加するクレート・npm パッケージは、その時点の最新の安定版を正確なバージョンで指定し、`Cargo.lock` と `package-lock.json` をコミットする。初回の取得にはネットワークが必要（`.reifu.jsonc` の `sandbox.network_access` は `true`）。

## 2. コンポーネント分割と依存方向

```text
ui/ (TypeScript)          ── Tauri IPC（invoke / event）のみ ──┐
                                                               ▼
src-tauri/ (app)          Tauri の起動・ウィンドウ・IPC コマンド・イベント送信・アプリの状態
   │        │
   │        ▼
   │   crates/shikiban-infra   ファイル IO・子プロセス（reifu / git / 起動）・Windows 固有の処理
   │        │
   ▼        ▼
crates/shikiban-core      純粋なドメイン（IO なし・プロセス起動なし・Tauri なし）
```

* 依存は上から下への一方向のみ。`shikiban-core` はファイル IO・プロセス起動・`tauri` に依存しない。`shikiban-infra` は `tauri` に依存しない。
* IO を伴う処理のうちテストで差し替えたいものは `shikiban-core` の trait にする。
  * `FsProbe`: パスの正規化・実在確認・ディレクトリ判定。
  * `Launcher`: 起動計画（`LaunchPlan`）の実行。
* UI は `ui/src/api.ts` だけが `invoke` / `listen` を呼ぶ。他の UI モジュールは `api.ts` の型付き関数を使う。

### 2.1 各コンポーネントの責務

| コンポーネント | 主なモジュール | 責務 |
| :---- | :---- | :---- |
| `shikiban-core` | `config` | TOML 設定の型・既定値・内蔵定義とのマージ・バリデーション（02 §2.1・§3） |
|  | `state` | `state.json` の型、`projects` の追加・更新・上限、一覧の並び |
|  | `path_policy` | UNC の拒否、プロジェクト内判定（正規化済みのパス同士で比較）、新しいプロジェクト名・機能追加ワークツリー名の検査 |
|  | `launch` | エージェント・エディターの定義と作業ディレクトリ・最初の指示から `LaunchPlan`（program / args / cwd / 方式）を作る。`{prompt}` の置き換え、`.cmd` の包み方、`wt` の `;` エスケープ、危険文字の拒否 |
|  | `chat` | AI チャット（仕様 022 §3.6）の AI 列挙・本文と会話 ID の検査・引数と標準入力の組み立て・1 行 1 JSON 出力の解析 |
|  | `reifu` | reifu の引数の組み立てと、JSON / NDJSON の型と解析、終了コードの意味づけ、ランの表示状態のリデューサー |
|  | `git` | Git の引数の組み立てと、`status --porcelain -z`（`--ignored` を含む）・`rev-list --left-right --count`・`show-ref --verify --quiet`・`log -z`・`merge-tree --write-tree --name-only`・`merge` / `--abort` の解析とコミットハッシュ検査 |
|  | `stage` | 段階の判定（02 §4.2）と「次にやること」 |
|  | `setup` | セットアップ項目の定数表、状態判定（`evaluate_setup`）、winget / npm / rustup / vswhere / `git config` の引数組み立て、Git 名前・メール検証、reifu リリース選択・URL/リダイレクト許可ホスト・チェックサム・zip パス検証、`PATH` 合成・追加 |
| `shikiban-infra` | `store` | 設定・状態ファイルの読み書き（アトミックな置き換え）。保存先のディレクトリは引数で受ける |
|  | `fs` | `FsProbe` の実装（`dunce::canonicalize`）、ツリーの 1 階層分の列挙、ワークスペースフォルダー直下の reifu プロジェクトと bare 構成のワークツリー（`<hub>/*`・`<hub>/worktrees/*`）の列挙、`add_project` 時の `<hub>` 既定ワークツリー解決・消えたワークツリーの付け替え先解決 |
|  | `worktree` | git を起動せずに `.git`・`gitdir`・`commondir`・`HEAD`（64 KiB 上限・1 グループ 100 件上限・リンク/ジャンクション不可・指し返し検証・`.reifu.jsonc` あり）を読み、グループ情報・基準ワークツリー・仲間ワークツリーを検出する（仕様 023 §3.1〜§3.2） |
|  | `exec` | 実行ファイルの解決（絶対パス、`PATH` / `PATHEXT`、既知の場所、App Execution Alias）と、単発の子プロセスの実行（`CREATE_NO_WINDOW`、タイムアウト、stdout / stderr の並行読み取り）。reifu と Git の共通部分 |
|  | `launch` | `LaunchPlan` の実行（`wt.exe` の有無の判定、`CREATE_NEW_CONSOLE`、待たずに切り離す） |
|  | `chat` | AI チャット子プロセスの実行（別スレッドで標準入力へ書いて閉じ、stdout / stderr を並行読み取り。Windows の Job Object によるプロセスツリーごとの停止と `.cmd` の包み方） |
|  | `app_icon` | 作ったアプリのアイコン（`build/icon.png`）の読み込みと、PNG・大きさを確かめてからの置き換え |
|  | `installer` | 出力先フォルダー直下から最新のインストーラー（`.exe` / `.msi`）を検出する（仕様 021） |
|  | `references` | Phase 0 の資料を `docs/references/` にコピーする（上限・同じ名前の番号付け・プロジェクトの外を指すリンクの拒否） |
|  | `reifu_client` / `git_client` | `exec` の上に、reifu と Git の操作を型付きで用意する。ランの管理（stdin パイプ、行単位の読み取り、中止、10 秒後の強制終了）は `reifu_client` |
|  | `setup` | `SetupService`（環境確認・単一導入・Git グローバル設定・プリセット不足ツール確認）、`registry`（レジストリ `Path` 読み書き・`WM_SETTINGCHANGE`・プロセス `PATH` 取り直し）、`reifu_download`（許可ホスト限定 HTTPS 取得・SHA-256 検証・zip 展開）、`runner`（行単位ストリーミング実行・中止・タイムアウト）、`processes`（Windows API のプロセス一覧と裏で続くインストーラーの検出） |
| `src-tauri` | `main` / `app` | プラグイン登録、多重起動の防止、ウィンドウを閉じるときの確認、起動時バックグラウンド検出（実行ファイル・セットアップ） |
|  | `commands` | UI 向け IPC コマンド（§2.2） |
|  | `runs` | 実行中のランの一覧（プロジェクトごとに 1 つ）、進捗イベントの送信、終了時の一括中止 |
|  | `overview` | 全プロジェクトの状態（`get_project_overview` / `list_running`）と、一覧にないパスの拒否（仕様 022 §3.3） |
|  | `project_docs` | 選択中プロジェクトの `docs/specs`・`docs/design` 直下 Markdown 文書の一覧・本文読み込み（1 MiB 上限・リンク脱出拒否、仕様 022 §3.5） |
|  | `chat` | AI チャット IPC（`chat_send` / `chat_cancel` / `chat_reset`）、`chat-event` の送信、「プロジェクト × AI」ごとの会話 ID と同時送信の排他、アプリ終了時の一括停止 |
|  | `settings` | 設定画面からの変更を検証してアトミックに保存し、設定の更新を通知する |
|  | `updates` | reifu と shikiban の更新確認、版ごとの見送り、ラン・導入との排他、更新の実行 |
|  | `executables` | 003 の実行ファイル一括検出のバックグラウンド実行と `executables-detected` 送信 |
|  | `setup` | 起動時のセットアップ確認・単体・まとめて共通の導入待ち行列と状態・ログイベント送信（`setup-checked` / `setup-state` / `setup-log`）、Git 設定、`%USERPROFILE%` でのログイン起動 |
| `ui` | `api.ts` / `projects.ts` / `dashboard_poller.ts` / `progress_view.ts` / `specs_view.ts` / `markdown.ts` / `chat.ts` / `new_project.ts` / `add_feature_dialog.ts` / `worktree_actions.ts` / `project_view.ts` / `tree.ts` / `context_menu.ts` / `reifu_panel.ts` / `phase0_dialog.ts` / `project_commands.ts` / `app_icon.ts` / `commit_dialog.ts` / `run_view.ts` / `settings.ts` / `first_run_setup.ts` / `toast.ts` | 3 列レイアウト（左: プロジェクト一覧のワークツリーツリー・状態・キーボード操作・フォーカス/スクロール/開閉保持・ポーリング・ウィンドウ復帰時の差分チェック再取得、中央: 進捗・仕様タブ・安全な Markdown 描画・段階・マージ/片付けボタン・reifu パネル・ツリー、右: AI チャット）、新規作成と導入・機能追加ワークツリー作成・マージ/衝突解消/片付け確認・Phase 0 の資料・コミット確認・ランの進み具合・設定・初回起動時のセットアップと案内バナー |

### 2.2 IPC コマンド

`get_config` / `save_config(settings)` / `reload_config` / `open_config_file` / `detect_executables`、`list_projects` / `add_project` / `remove_project` / `select_project` / `create_feature_worktree(project, name)` / `preview_worktree_merge(project)` / `merge_worktree(project, expected_head)` / `preview_worktree_removal(project)` / `remove_worktree(project)`、`list_presets` / `check_setup_target` / `preview_setup` / `apply_setup` / `git_init`、`get_project_status`（段階を含む）、`get_project_overview(project)` / `list_running()`、`list_project_docs(active_phase?)` / `read_project_doc(path)`、`launch_agent(agent_id, dir?, prompt?: "phase0" | "add_feature" | "investigate" | "resolve_merge", investigation_project?)`、`open_in_editor(editor_id)`、`list_dir(dir)`、`commit_preview` / `commit_apply(message)`、`reifu_sync(apply)` / `reifu_link(mode)`、`reifu_run_start(project, options?, network?, recovery?)` / `reifu_investigate(project, secret_scan?)` / `reifu_scan_unpushed(project)` / `reifu_run_cancel(project)` / `reifu_cancel_and_exit`、`chat_send(project, agent, message, allow_edit)` / `chat_cancel(project, agent)` / `chat_reset(project, agent)`、`setup_get_status` / `setup_check` / `setup_install_item(item)` / `setup_install_required` / `setup_cancel_install` / `setup_cancel_queued(item)` / `setup_set_git_identity(name, email)` / `setup_launch_agent(agent_id)`。

* パスを受け取るコマンドはすべて Rust 側で `path_policy` を通す。`prompt` は種類だけを受け取り、文字列は設定から引く（UI から任意の文字列を渡させない）。
* `setup_install_item` は `SetupItemId` の列挙値のみ、`setup_launch_agent` は内蔵エージェント ID のみを受け取り、UI から winget のパッケージ ID・作業ディレクトリ・任意の引数を渡せない。イベントは `setup-checked`（確認結果）・`setup-state`（導入状態変化）・`setup-log`（子プロセス出力 1 行）を送る。

## 3. ディレクトリ構成

```text
shikiban/
├── AGENTS.md / CLAUDE.md / GEMINI.md
├── .reifu.jsonc
├── README.md
├── Cargo.toml                 # workspace（crates/*, src-tauri）
├── Cargo.lock
├── package.json               # Vite・TypeScript・vitest・@tauri-apps/cli
├── package-lock.json
├── vite.config.ts             # root = ui/、出力 = dist/
├── tsconfig.json
├── crates/
│   ├── shikiban-core/
│   │   ├── src/{lib,chat,config,state,path_policy,executables,launch,reifu,git,stage,setup,error}.rs
│   │   └── tests/
│   ├── shikiban-infra/
│   │   ├── src/{lib,store,fs,exec,launch,chat,references,app_icon,installer,reifu_client,git_client}.rs
│   │   ├── src/setup/{mod,registry,reifu_download,runner}.rs
│   │   └── tests/{fixtures/, *.rs}
│   ├── fake-reifu/            # テスト専用の偽 reifu（環境変数で決まった出力を返す。配布物に含めない）
│   └── fake-winget/           # テスト専用の偽 winget（配布物に含めない）
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   ├── icons/
│   └── src/{main,app,chat,commands,executables,overview,project_docs,runs,settings,setup,error}.rs
├── ui/
│   ├── index.html
│   └── src/{main,api,projects,dashboard_poller,progress_view,specs_view,markdown,chat,new_project,add_feature_dialog,project_view,tree,context_menu,reifu_panel,phase0_dialog,project_commands,app_icon,commit_dialog,run_view,settings,first_run_setup,toast}.ts
│       └── *.test.ts
├── docs/
│   ├── design/
│   └── specs/
└── prompts/
    ├── README.md / phase0.md / add_feature.md / review.md
    └── phases/
```

## 4. セキュリティ境界・環境差異

* **ファイル操作境界**:
  * shikiban 自身が書き込むのは、設定ディレクトリ（`%APPDATA%\shikiban\`）に加えて、ユーザーがセットアップ画面で reifu の「入れる」を押したときの `%LOCALAPPDATA%\Programs\reifu\`（SHA-256 と zip パス検証が完了したあとに一時ファイルからアトミック置換で `reifu.exe` を配置）と `HKCU\Environment` の `Path`（値の種類 `REG_EXPAND_SZ` / `REG_SZ` を保ったまま末尾に追加し `WM_SETTINGCHANGE` を送信）だけ。Git のグローバル設定（`~/.gitconfig`）は Git 自身に書かせる。プロジェクトへの変更は reifu（`new` / `init` / `sync` / `link` / `run`）と Git（`init` / `add` / `commit`）に任せ、どれもユーザーの確認後にだけ実行する。
  * ツリーの列挙とエージェントの作業ディレクトリは、正規化後にプロジェクトの内側であることを確かめる。シンボリックリンク・ジャンクションでプロジェクトの外に出るものは開かない。**唯一の例外**はセットアップ画面の「ターミナルで起動」ボタン（`setup_launch_agent`、仕様 005 §3.8）だけで、作業ディレクトリを `%USERPROFILE%` に固定し、最初の指示なしで起動する（UI からパスや引数は受け取らない）。
  * テストは実際の `%APPDATA%`・`%LOCALAPPDATA%\Programs\reifu\`・Windows レジストリ・実プロセスの `PATH` に書かない。保存先や環境・レジストリ・HTTP 通信・子プロセス実行は引数または trait で差し替える。
* **子プロセス**:
  * `std::process::Command` に配列で渡し、シェルを使わない（02 §3）。`.cmd` / `.bat` だけ `cmd.exe /d /c` で包み、危険文字を拒否する。Rust 標準ライブラリの BatBadBut 対策（1.77.2 以降）にも頼るが、それだけに任せない。
  * reifu と Git、セットアップ導入コマンド（winget / npm / rustup / vswhere）は `CREATE_NO_WINDOW` で起動し、stdout と stderr を別スレッドで最後まで読み続ける（reifu の背圧の仕様に合わせる）。セットアップ導入で外から入る値は検証済みの Git の名前・メールアドレスのみで、他のコマンド・パッケージ ID・引数はすべて定数に固定する。
  * AI チャット（仕様 022 §3.6）では、自由な文字列（本文）は必ず標準入力だけで渡し、コマンドライン引数には定数と検査済みの会話 ID（`^[0-9A-Za-z-]{1,64}$`）および設定の `AgentDef.command[1..]` だけを使う。標準入力は別スレッドで書き込んで閉じ、stdout / stderr も別スレッドで読む。`.cmd` / `.bat` は既存の `cmd.exe /d /c` の包み方と危険文字検査を再利用する。停止とアプリ終了時は Windows の Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + `TerminateJobObject`、失敗時は `taskkill /T /F`）でプロセスツリーごと止める。会話の中身はログやファイルに書かない。
  * Git の操作は `init` / `status`（`--ignored` を含む） / `rev-parse` / `rev-list` / `show-ref` / `log` / `merge-tree` / `merge-base` / `merge`（`--ff-only` / `--no-ff` / `--abort`） / `add -A` / `commit` と、セットアップ時の `config --global --get` / `config --global`（`user.name`・`user.email` のみ）に限る。`push` / `reset` / `checkout` / `clean` / `branch -D` などを組み立てる関数を作らない。
  * New・導入では、ジャンクションを解決した対象の直下に `.git` がなければ、ドライブのルートまで最も近い親の `.git` ファイルまたはディレクトリを探す。プレビューで親を表示し、適用時にも reifu の起動前に再検査する。入れ子になる場合はユーザーの確認を必須とする。
* **Tauri の権限・ネットワーク境界**:
  * フロントエンドには shell / fs プラグインを渡さない。capability は `core:default` と、フォルダー選択用の `dialog:allow-open` だけ（updater の `check` / `download` / `install` / `download-and-install` は明示的に deny し、更新は Rust 側の `updates` のコマンドからだけ行う）。プロセス起動・ファイル読み取り・reifu ダウンロードはすべて Rust 側の IPC コマンドで行い、引数をそこで検証する。
  * CSP は `default-src 'self'; img-src 'self' data:`（`data:` の画像は作ったアプリのアイコンの表示のため。仕様 017）。reifu の導入と旧版の置き換え（`shikiban-infra::setup::reifu_download`）は、許可ホスト 4 種（`api.github.com` / `github.com` / `objects.githubusercontent.com` / `release-assets.githubusercontent.com`）への接続・リダイレクトを許可し、SHA-256 検証が完了してから書き込む。shikiban 自身の配布元は Tauri の設定で固定し、配布物を公開鍵で検証してからインストーラーを起動する。
* **OS / WSL 差異**:
  * パスは Windows 形式で扱い、`\\?\` は `dunce` で外す。UNC（`\\wsl$` を含む）は MVP では拒否する。
  * 生成・編集するファイルは UTF-8（BOM なし）・LF。
  * 子プロセスの出力は UTF-8 として読み、単発操作の壊れたバイト列は置換文字にする。ランの stdout で壊れた UTF-8 や JSON を検出した場合は stdin を閉じて中止する（Git の出力は `-c core.quotepath=false` を使わず、`-z` で受ける）。

## 5. テスト戦略

1. **単体テスト（`shikiban-core`、OS 非依存）**: 設定のマージとバリデーション（全項目の正常系・異常系）、`projects` の更新規則、`path_policy`（UNC・`..`・プロジェクト内判定・予約名）、`LaunchPlan`（`wt` / `console`、`{prompt}` の置き換え、`.cmd` の包み方、`;` のエスケープ、危険文字）、reifu の引数・JSON / NDJSON の解析・終了コード・ランのリデューサー、Git の引数と `porcelain -z` の解析、段階の判定（02 §4.2 の全行）。
2. **結合テスト（`shikiban-infra`、Windows）**:
   * `store`: 一時ディレクトリでの読み書き、壊れたファイル、アトミック保存。
   * `fs`: 隠す名前・2,000 件上限・プロジェクト外へのジャンクション（`junction` クレートで作る）・ワークスペースフォルダーの列挙。
   * `reifu_client`: `fake-reifu` を使い、`preset list` / `new` / `init`（dry-run を含む）/ `status` / `sync`（警告あり）/ `link --check`（Exit 3）/ `run --stream-json`（イベント列・reifu 0.20 形式の引数 `--agent` / `--force`・stdin を閉じての中止・壊れた出力・非ゼロ終了・タイムアウト）を確かめる。
   * `git_client`: 一時ディレクトリで本物の `git` を使い、`init` → ファイル作成 → `status` → `add -A` → `commit` を確かめる（テスト内で `user.name` / `user.email` を環境変数で渡し、グローバル設定を変えない）。`git` がない環境ではテストを失敗させ、理由を出す。
   * `launch`: 起動計画の検証に加え、`console` 方式でテスト用のヘルパーを起動し、作業ディレクトリと引数が正しく渡ることを確かめる。
3. **セキュリティテスト**: `..`・UNC・ジャンクションでの脱出、`.cmd` 経由の危険文字、`wt` の `;`、制御文字入りの設定、壊れた設定ファイルを上書きしないこと、UI から任意の最初の指示を渡せないこと、Git の危険なサブコマンドを組み立てられないこと。
4. **UI テスト（vitest）**: 段階から「次にやること」の表示を作る処理、ランの担当の選択肢、ツリーの展開状態、新規作成の入力検査、設定フォームの検証など、DOM に依存しない純粋な関数。
5. **手動の E2E**: 実際に「New → Phase 0 開始 → 設計をコミット → run 開始」を小さな試験用プロジェクトで通し、`docs/specs/001_initial_mvp.md` の §3 で確かめる。
6. **完了検証コマンド**: `.reifu.jsonc` の `workflow.verify_steps` に以下を設定し、`reifu hook verify` で自動検証する。
   * `cargo fmt --all --check`
   * `cargo clippy --workspace --all-targets -- -D warnings`
   * `cargo test --workspace`
   * `npm run typecheck`
   * `npm test`
   * ビルドの確認はフェーズ完了時に `npm run tauri build -- --no-bundle` で行い、MVP の配布確認では `npm run tauri build` で NSIS を生成する（時間がかかるので verify_steps には入れない）。

## 6. 設計判断・ハマりどころメモ（ADR）

* Phase 5 のランの開始と中止の IPC は選択中のプロジェクトに限定する。実行中のプロセスは Rust がプロジェクトごとに保持し、`reifu-run-event` にはラン自身のプロジェクトを付ける。UI は進捗をプロジェクト別に保持し、終了後に段階を取り直す。別のプロジェクトを表示中は次に選択したときに取り直す。
* ランの stdout と stderr は独立したスレッドで読む。中止は stdin の EOF で通知し、Rust が 10 秒後の強制終了を担う。通常のウィンドウ終了では Rust が閉じる操作を止め、確認後に全ランを並行して中止する。強制終了の対象は reifu のプロセスだけで、reifu が起動したエージェントのプロセスは残りうる（MVP の制約。必要になったらジョブオブジェクトでまとめる）。
* ランの一覧は正規化したパスで重複を防ぐ。`reifu-run-event` の `project` には UI が渡したパス（ジャンクション経由の場合もある）を入れ、中止は UI のパスと正規化したパスのどちらでも引けるようにする。
* 設定の保存では、ファイルを読み直して読み込み済みの設定と違えば保存を拒否し、再読み込みを求める（「設定ファイルを開く」で編集した内容を、設定画面の保存で上書きしないため）。
* 設定の保存 IPC は一般設定・ツリー・有効な定義の ID だけを受け取る。設定の保存と再読み込みは `config-changed` で UI に伝え、プロジェクト一覧・段階・ツリーを取り直す。設定ファイルは固定のパスを Windows の既定アプリで開く。拡張子に関連付けがなければアプリの選択を表示する。

* Phase 4 では、入力中の `check_setup_target` がファイルシステム上の作成先を検査する。プレビューと適用はそれぞれ対象とその時点のプリセット一覧を再検査する。新規作成先の存在検査は壊れたリンクも検出する。
* Git 操作は選択中のプロジェクトを対象とする。プロジェクト直下の `.git`（ディレクトリまたは worktree のファイル）を確認し、親のリポジトリに変更を加えない。設計のコミットはプロジェクト単位の同じ排他ロック内で `git add -A` と `git commit` を順に実行する。コミットに失敗すると Git のエラーを表示し、ステージング済みの変更は Git に残る。
* Git リポジトリかどうかは、新規作成・導入ではプロジェクト直下の `.git` で、段階の判定では reifu の `runner.git_repo` で決まる。新しい入れ子のリポジトリを作る場合、確認画面で親リポジトリを示して同意を得る。
* Phase 4 の検証環境では Windows Terminal の実行エイリアス `wt.exe` へのアクセスが拒否された。New から Windows Terminal での対話開始までの実機確認は、通常の Windows セッションで行う。

* `2026-11-28`: GUI は Tauri 2。フォルダー選択・多重起動の防止がプラグインでそろい、将来 xterm.js で内蔵ターミナルを足しやすい。egui / Slint は不採用。
* `2026-11-28`: MVP は Windows のみ。OS に依存するのは子プロセスの起動方法（`wt` / `CREATE_NEW_CONSOLE` / `.cmd`）とパスの扱いだけなので、他 OS は `shikiban-infra::launch` と `path_policy` を足せば対応できる。
* `2026-11-28`: 最初は IDE ウィンドウへの吸着・追従と、IDE が開いているフォルダーの自動検出を MVP に入れていたが、外した。エージェントは外部ターミナルで動かすので、連動で得られるのは「パスを選ばなくて済む」「IDE の横に出る」だけで、そのために Win32 のウィンドウ追従・タイトル解析・IDE の状態ファイルの読み取りという壊れやすい部分を抱えることになる。ユーザーの本当の手間は「reifu new のあとターミナルを開いて Phase 0 をコピペすること」で、それはプロジェクト中心のアプリで解消できる。向きを逆にして、アプリからエディターを開く（「エディターで開く」）。
* `2026-11-28`: 対話（Phase 0 / 機能追加）は外部ターミナル（Windows Terminal の新規タブ）で行う。エージェントに最初の指示を引数で渡して対話モードで起動する（例: `claude "<指示>"`、`codex "<指示>"`、`gemini -i "<指示>"`）。指示はプロンプトファイルの全文ではなく「ファイルを読んで従って」という短い固定の文字列にして、コマンドラインの長さ・エスケープ・文字コードの問題を避ける。
* `2026-11-28`: 対話が終わったことは自動で検出しない（外部ターミナルのプロセスを追わない）。段階は `status` の取り直しで判定し、ウィンドウが前面に戻ったときにも取り直す。
* `2026-11-28`: Antigravity の対話モードは `agy -i "<指示>"`（`--prompt-interactive`）で始める（agy 1.5.18 / 1.5.19 の `--help` で確認）。非対話の `--print` は値としてプロンプトを受け取り、stdin を読まない。ヘッドレスではコマンド実行の権限が自動で拒否されるので、`settings.json` の `permissions.allow` か `--dangerously-skip-permissions` が要る。
* `2026-11-28`: UI はフレームワークなしの TypeScript。右クリックメニューも HTML で作る（ネイティブメニューより見た目と挙動を制御しやすい）。画面が増えて辛くなったら、その時点でフレームワークを入れるか判断する。
* `2026-11-28`: 設定は TOML（手で編集しやすく、コメントを書ける）。reifu の `.reifu.jsonc` とは別物。
* `2026-11-28`: ランの寿命は shikiban に紐づく（`--cancel-on-stdin-eof` を使うので、shikiban が終わるとランも中止される）。ランを shikiban から切り離したくなったら、外部ターミナルで `reifu run` を起動する方式を足す。
* `2026-11-28`: Tauri 2 の `app.path().app_config_dir()` は識別子（`dev.shikiban.app`）配下になるため、`%APPDATA%\shikiban\` に一致させる目的で `app.path().config_dir()?.join("shikiban")` を使う。
* `2026-11-28`: ワークスペース列挙では `symlink_metadata` に加え、Windows の `FILE_ATTRIBUTE_REPARSE_POINT`（`0x0000_0400`）を検査してシンボリックリンクと NTFS ジャンクションの両方を辿らないようにする。
* `2026-11-28`: TypeScript 7（`tsc --noEmit`）では CSS の副作用インポート（`import "./styles.css"`）に型宣言が必要なため、`ui/src/vite-env.d.ts` で `/// <reference types="vite/client" />` を読み込む。
* `2026-11-28`: Windows の `PATH` 解決では、npm や VS Code が配置する拡張子なしの Git Bash 用シム（`claude`, `codex`, `code`, `zed` やドット入り名 `my.tool`）を誤選択しないよう、拡張子が `PATHEXT`／標準実行拡張子（`.exe`/`.cmd`/`.bat`/`.com`）でない限り常に `PATHEXT`（既定 `.COM;.EXE;.BAT;.CMD`）を付与して通常ファイルを探索する。また `PATH` に含まれる UNC や相対パス（`.`）にはファイルシステムアクセス自体を行わずにスキップする。
* `2026-11-28`: `.cmd` / `.bat` を `cmd.exe /d /c` で起動する際、実行ファイルパスと引数の両方に空白が含まれると `cmd.exe /c` が両端の `"` を剥がす Windows 仕様がある。`shikiban-infra::launch` では危険文字（`"`・制御文字を含む）を多層防御として再検証したうえで、`Console` / `DetachedGui` は `%SystemRoot%\System32\cmd.exe` を解決し空白およびバッチ区切り文字（`;`, `,`, `=`）を含む要素を引用して `CommandExt::raw_arg` で外側から二重引用（`""<cmd>" "<arg>""`）して渡す。`WindowsTerminal` 経由で `cmd.exe /d /c` を起動する場合は `/c` の直後に `call` を挿入して `cmd.exe /c` のクォート剥がしを回避する。また `CREATE_NEW_CONSOLE` 時は新しいコンソールウィンドウへ標準入出力を割り当てるため `Stdio::null()` を指定せず既定継承のままにする。
* `2026-11-28`: プロジェクト単位の排他制御（`ProjectBusyTracker`）を `shikiban-infra::exec` に配置し、`ReifuClient` と `GitClient` で共有する。`status` は読み取り専用のため排他対象外とし、`new` / `init` / `sync` / `link` および Git 書き込み操作（`init` / `add` / `commit`）と Phase 5 の `Run` が同一プロジェクトで重複したとき `busy` を返す。
* `2026-11-28`: `src-tauri` の `get_project_status` / `reifu_sync` / `reifu_link` は `async fn` として実装し、`AppRuntime` の Mutex から設定・クライアントをスナップショットした直後にロックを解放し、`tauri::async_runtime::spawn_blocking` 上で子プロセスを実行する。これにより UI 応答性を保ちつつ同一プロジェクトの並行リクエストで `busy` が機能する。
* `2026-11-28`: `crates/fake-reifu` はワークスペース内のテスト専用バイナリクレートとし、`shikiban-infra` の結合テストでは `cargo build -p fake-reifu --message-format=json` の出力からバイナリパスを動的に取得して使用する（Tauri の配布バンドルには含めない）。
* `2026-11-28`: `GitClient::has_head_commit`（`git rev-parse --verify HEAD`）は、非英語ロケール環境でも未コミット初期リポジトリと非 Git リポジトリ・権限エラー（`dubious ownership`）を誤判定しないよう `LC_ALL=C` を付与して実行し、Exit 128 のうち stderr に `needed a single revision` を含む場合のみ `Ok(false)` とする。
* `2026-11-29`: Phase 6 では `.git` の存在を `FsProbe` で確認し、親リポジトリを検出する。Git コマンド、Git の環境変数や `.gitignore` に依存せず、親の `.git` の内容が壊れていても警告する。プレビュー後に親が初期化された場合は適用を拒否し、UI がプレビューを取り直す。
* `2026-11-29`: Phase 7 の既知の場所と GoLand のフォルダー名の解析は `shikiban-core::executables` に定義する。`shikiban-infra::exec` は設定の絶対パスを単独で確認し、コマンド名は `PATH`、仕様 003 §3.2 の固定候補の順で探す。環境変数とファイルシステムはテストで差し替えられる。GoLand は JetBrains 直下だけを列挙し、バージョンを数値列で比較する。
* `2026-11-29`: Phase 7 の起動・設定の更新・「探し直す」の一括検出はバックグラウンドで実行し、最新の要求に対して `executables-detected` を送る。設定画面はイベントを購読してから初回の検索を要求する。起動イベントが購読より先に届く場合も一覧を表示できる。
* `2026-11-29`: Phase 7 で検出されたパスを設定へ書くとツールを更新した際に古い絶対パスが優先されるため、絶対パスの指定はユーザーが行う。実行時は毎回解決する。インストール先の変化を次の操作で拾えるため、実行ファイル解決のキャッシュは持たない。設定の絶対パスに拡張子がなければ、そのパスに `PATHEXT` を足した名前だけを確かめる（PATH や既知の場所は探さない）。
* `2026-11-29`: Phase 8 では reifu の `runner.pending_phases` を使って、完了済みのランに新しいフェーズが追加されたときの段階を判定する。IPC の `reifu_run_start(project, options)` は `options.skip_completed` を core に渡し、core が `--resume` との併用を拒否する。完了フェーズの引き継ぎは reifu が行う。`pending_phases` を返さない旧版 reifu では、最新ランだけで段階を判定する。開始ダイアログの `--resume` の既定は段階の「中断あり」（`completed` 以外、または `completed < total`）にそろえ、表示と既定値が食い違わないようにする。
* `2026-11-29`: Phase 9（初回起動時のセットアップの確認・導入基盤）では、reifu の HTTPS 取得に `ureq`（`default-features = false, features = ["rustls", "gzip"]`、OpenSSL 非依存の同期クライアントで自動リダイレクトを無効化してホップごとに許可ホストを検査）、SHA-256 照合に `sha2`、zip 展開に `zip`（`default-features = false, features = ["deflate-flate2"]` で余計な C 圧縮依存を排除）、Windows レジストリ `Path` 読み書きに `winreg`（`REG_SZ` / `REG_EXPAND_SZ` の型を保持）、`WM_SETTINGCHANGE` 送信に `windows-sys` を採用した。`ureq` の rustls ルート証明書バンドル `webpki-roots` が使用する `CDLA-Permissive-2.0` はコピーレフト義務のないデータ用パーミッシブライセンスであり、`THIRD_PARTY_LICENSES.md` への同梱で MIT 配布と両立するため `about.toml` の `accepted` に追加した。
* `2026-11-29`: Phase 9 で reifu のダウンロード通信をフロントエンドではなく Rust 側（`shikiban-infra::setup`）に限定した理由は、UI の CSP を `default-src 'self'` のまま変えずに保てること、リダイレクト先のホスト許可表・5 分の全体上限・100 MB の展開上限・SHA-256 検証・zip パストラバーサル検査をすべて Rust 側で一貫して強制し、検証完了までディスクへ一切書き込まないためである。また `crates/fake-winget` を `fake-reifu` と同じワークスペース内テスト専用バイナリとして追加し、本物の winget・レジストリ・環境変数・GitHub に触れずに導入フローを結合テストできるようにした。
* `2026-11-29`: Windows 10/11 の `%LOCALAPPDATA%\Microsoft\WindowsApps\` に配置される `winget.exe` や `wt.exe` は MSIX の App Execution Alias（`IO_REPARSE_TAG_APPEXECLINK = 0x8000001B`）であり、通常の `CreateFileW` を伴う `dunce::canonicalize` が `ERROR_CANT_ACCESS_FILE`（1920）で失敗する。`shikiban-infra::exec::canonical_local_file` では通常のファイル解決に失敗した場合に限り、ワイルドカード・UNC を拒否したうえで親ディレクトリを正規化し、`FindFirstFileW` で厳密に `FILE_ATTRIBUTE_REPARSE_POINT` かつ非ディレクトリかつ `dwReserved0 == IO_REPARSE_TAG_APPEXECLINK` であることを確認して解決する（壊れたシンボリックリンクやジャンクションは従来どおり拒否する）。
* `2026-11-29`: Phase 10 の起動時セットアップ確認は `app.setup` でバックグラウンド実行し（起動を待たせない）、結果を `SetupManager` にキャッシュしたうえで `setup-checked` イベントを送る。UI は `onSetupChecked` / `onSetupState` を購読した直後に `setup_get_status` で直近キャッシュも参照するため、起動イベントが購読より先に届いても取りこぼさず、二重確認も発生しない。自動オープンは UI 側のメモリ上フラグで 1 セッション 1 回に限り（`state.json` には保存しない）、必須が欠けている間はプロジェクト画面上部に案内バナーを出し続ける。
* `2026-11-29`: Phase 10 の「足りない必須の項目をまとめて入れる」（`setup_install_required`）は、フォーム入力が必要な `GitIdentity` やユーザーが契約・利用するものを個別に選ぶ AI エージェント行を除き、自動導入できる必須項目（`Git` → `reifu`）を表の上から順に 1 つずつ実行する。導入のたびに `SetupService` が `PATH` を取り直して項目を再確認し、`src-tauri` が 003 の `executables::schedule` も再実行して設定画面・メイン画面の検出状態と同期する。
* `2026-11-29`: Phase 10 のエージェントログイン起動（仕様 005 §3.8）は、通常の `launch_agent` と分離した専用 IPC `setup_launch_agent(agent_id)` と `shikiban_core::launch::plan_agent_for_login` として実装した。`agent_id` は内蔵セットアップ対象 4 種のみを許可し、作業ディレクトリは `%USERPROFILE%` に固定、最初の指示（`PromptKind`）は型レベルで渡せない構造にして、プロジェクト内作業ディレクトリ制約の例外をこのボタンだけに閉じ込めた。
* `2026-11-29`: Phase 10 の New・導入プレビュー（仕様 005 §3.9）では `SetupPreview.missing_tools` にプリセット不足ツールを載せ、UI は「このプリセットのランには <ツール> が要ります」と「セットアップを開く」ボタンを表示しつつ作成・導入自体は止めない。`SetupService::missing_tools_for_preset` は表にないプリセット（`minimal` や独自プリセット）で外部コマンドを起動せず即座に空配列を返す。
* `2026-11-29`: Phase 10 のレビューで、導入（単体・まとめて）が `Err`（`busy` など）で終わると `SetupManager` のキャッシュに「導入中」の印が残り、UI のメイン画面が保持する状態から開き直したセットアップ画面が導入中のまま閉じられなくなることが分かった。エラーで終わるときも、導入前（まとめての場合は直前）の確認結果に戻してキャッシュし、`installing_item: None` の `setup-state` を送ってから `Err` を返す。
* `2026-11-29`: Phase 11 では API キー利用者向けの Gemini CLI を内蔵エージェントの最後に置き、既定で無効にする。設定の有効化は内蔵定義との差分として保存し、既定値に対する移行処理は設けない。セットアップを確認するたびに Gemini CLI の解決・設定と併せて、ユーザー、マシンの順に環境変数のレジストリ値のサイズを問い合わせ、未登録ならプロセス環境で空でない値の有無を調べる。確認処理には真偽値だけを渡し、セットアップ中に起動する子プロセスへのキーの継承を除外する。行から npm で導入して解決できたら、有効化を保存してから導入後の状態を通知する。Google アカウントでのログインは Antigravity を案内する。レビューで、有効化の保存に失敗すると（設定の外部変更など）導入前の結果に戻して「未導入」と表示してしまうことが分かったため、有効化の失敗では導入後の確認結果を残してから `Err` を返す。
* `2026-11-29` Phase 12。導入は `SetupManager` が所有する待ち行列で 1 件ずつ実行する。複数のインストーラーが共有する PATH・レジストリの更新や権限確認の競合を避け、直前の導入結果と PATH の取り直しを次の項目に引き継ぐため。追加、取り消し、中止、次の項目への遷移は同じロックで同期する。UI は改訂番号付きの `setup-state` と `setup-log` を購読し、開き直すときは `setup_get_status` も参照する。
* `2026-11-29` Phase 12。winget の非対話実行ではダウンロード中や初回のパッケージ一覧更新中に出力が途切れ、表示もバージョンや言語で変わりうる。出力から割合を推定せず、開始時刻からの経過時間と最後のログを表示する。経過時間はログの到着と独立して更新する。
* `2026-11-29` Phase 12 のレビュー。待ち行列の処理が最初に入れたときの設定を使い続け、あとから足した項目の導入・導入後の確認（エージェントの有効・無効など）と実行ファイルの一括検出が、途中で変えた設定を反映しないことが分かった。項目を始めるたびに今の設定を読み直す。読めないときは直前の設定で続け、実行中の印を残さない。
* `2026-11-29` Phase 13。Surface で winget 版 Codex に `codex` コマンドがなく、npm 版で `codex.cmd` を検出できた。セットアップでは固定引数 `install -g @openai/codex` を `npm.cmd` に渡す。PowerShell の実行ポリシーに依存せず、既存の PATH と `%APPDATA%\npm\codex.cmd` の解決を使える。
* `2026-11-29` Phase 13。winget の中止後に残るインストーラーを、Windows の Tool Help API が返す実行ファイル名で判定する。winget の終了コードやログからは残ったプロセスの稼働を判断できないため。shikiban の直下の `winget.exe` は除き、一覧の取得に失敗した場合は導入を進める。
* `2026-11-29` Phase 13。ワークスペースと New の親はいずれもプロジェクトを並べるフォルダーなので、設定を New の候補に使う。前回の作成場所も候補に残す。追加は明示のチェックと New の成功を条件とし、設定保存のエラーは作成結果に添えて返す。
* `2026-11-29` Phase 13 のレビュー。winget で入れた Codex への「npm で入れ直します」の案内（008 §3.1）は出さない。winget の一覧を確かめるには外部コマンド（`winget list`）が要り、確認のたびに数秒以上かかりうるため。「入れる」を押した時点で、裏のインストーラーのために全件を見送り、始める項目がないときは、待ち行列を完了扱いにする（`finished`）。そうしないと、まとめて入れるときの案内が残り続けるため。

* `2026-11-29`（仕様 009 §3.1〜§3.4）: 依存ダウンロードが必要な既存プロジェクトでネットワークが無効だと、npm・cargo・go の取得時にランが止まる。開始時に reifu の状態を読み、利用者の選択を受けて `sandbox network on` で設定と同期を行う。同期に失敗したらランを開始しない。設定変更が作業ツリーに残るので、許可時には未コミットの変更を含めて始めることを画面に示す。
* `2026-11-29`（仕様 009 §3.1・§3.2 のレビュー）: ラン開始前の `status`・`sandbox network on`・`logs` は、アプリ全体の状態のロックとランの登録表のロックを持たずに呼ぶ。登録表のロックはウィンドウを閉じる処理がメインスレッドで取るので、持ったまま reifu を待つと画面が固まるため。代わりに、開始前に登録表にそのプロジェクトを「開始中」として予約して二重の開始を止め、ロックを取り直してから reifu のランを起動する。終了の確かめと「中止して終了」は開始中の予約も実行中として数え、終了中に予約を解いたときは消した `BLOCKED_REPORT.md` を書き戻してから開始をやめる。
* `2026-11-29`（仕様 009 §3.2）: shikiban はネットワーク無効時の既知のログ文字列と reifu の秘密情報検出を判定する。一般の原因調査は、プロジェクトを作業ディレクトリとする既定エージェントに依頼する。再開時には表示した報告書の内容と最新ランのフェーズを再確認し、同期が成功してから報告書を削除する。
* `2026-11-29`（仕様 009 §3.3）: 一覧の種類は各プロジェクトの JSONC から直接読む。一覧を更新するたびにプロジェクトごとの reifu プロセスを起動するコストを避ける。
* `2026-11-29`（仕様 009 §3.4）: `reifu_scan_unpushed(project)` は選択中のプロジェクトに対し reifu の検査結果を返す。終了コード 2 を検出ありとして扱い、UI には伏せた値を渡す。
* `2026-11-29`（仕様 009 §3.5・§3.6）: 更新は利用者の操作で始める。ランの途中で reifu の挙動が変わることや、shikiban の再起動で作業が止まることを防ぎ、更新のタイミングを利用者が決められるようにする。Rust 側で更新・ランの開始・セットアップの導入を調停する。Tauri updater の IPC は WebView に公開せず、Rust の更新コマンドを通す。
* `2026-11-29`（仕様 009 §3.6）: shikiban は取得したインストーラーを起動して自身を置き換えるため、配置済みの公開鍵を信頼の起点として Tauri の署名検証を使う。reifu は既存の配布契約が提供する `checksums.txt` で SHA-256 を照合する。この照合は転送や配布物の不一致を検出し、配布元の真正性は GitHub への HTTPS に依存する。
* `2026-11-29`（仕様 009 §3.6）: 署名秘密鍵を失うと、既存の shikiban が信頼する鍵で新しいインストーラーに署名できない。別の鍵でリリースする場合は、新しい公開鍵を含む版を利用者が手動で入れ直してからアプリ内更新を再開する。署名用の秘密は Release のビルドステップだけに渡す。
* `2026-11-29`（仕様 009 §3.5 のレビュー）: reifu の版の比較は `MAJOR.MINOR.PATCH` の数字 3 つだけを対象にし、`dev` やプレリリースは比べられないものとして「更新が必要」を出さない。古い reifu かどうかは `reifu help version` の出力に `-check` があるかで見分け、なければ初回導入と同じ取得で置き換えて、置き換え後に最低バージョン以上であることを確かめる。
* `2026-11-29`（仕様 010 §3.1・§3.2）: shikiban の PATH は起動したプログラムから受け継ぐので、インストーラーの最後に起動すると Node.js・Codex を入れる前の値のままになり、セットアップ画面（固定の候補で探す）では見つかるのに reifu とターミナルでは見つからなかった。起動したときと確認のたびにレジストリから組み立て直し、固定の候補で見つけたエージェントのフォルダーも足して、子のプロセスがセットアップ画面と同じものを見つけられるようにする。レジストリを読めないときは受け継いだ PATH のまま続ける。
* `2026-11-29`（仕様 010 §3.4）: Codex は信頼していないプロジェクトの `.codex/` を読まない。信頼は利用者の `~/.codex/config.toml` に残り、ほかの Codex のセッションにも効くので、shikiban は聞いてから `reifu codex trust` を呼び、自分では書かない。断ったときはアプリの終了まで同じプロジェクトでは聞かない。
* `2026-11-30`（仕様 012 §3.1）: 利用の上限はプロジェクトではなくアカウントのものなので、どのプロジェクトの `status --json` で読んだ `agent_limits` も、UI のひとつの値として全体に使う。`until` を過ぎたものは読み直さずに上限中でなくし、1 分ごとに表示を更新する。shikiban は上限を自分で記録しない（記録は reifu の利用者ごとの場所にある）。
* `2026-11-30`（仕様 012 §3.2）: run 開始のダイアログでは上限中のエージェントを選べなくするが、プロジェクトの画面のエージェントの選択は既定のエージェントとして保存されるので選べるままにして、「エージェントを起動」を押せなくする。選んであった担当が上限中のときは選んだままにして理由を出し、復帰すれば何もせずに押せるようにする。「上限を解除」は課金でリセットしたときのためで、確かめてから `reifu limits clear` を呼ぶ（エージェントは deny しているので、shikiban の操作だけが解除する）。
* `2026-11-30`（仕様 017）: アイコンは reifu 020 が決めた `build/icon.png` だけを扱い、PNG 以外の変換や大きさの変換はしない（画像処理の依存を増やさず、electron-builder が `build/icon.png` から Windows のアイコンを作る）。大きさは IHDR で先に確かめ、通ったものだけを最後まで読んで壊れていないかを見る（巨大な画像を展開しない）。一時ファイルから置き換えるので、途中で失敗しても前のアイコンが残る。表示のために CSP に `img-src 'self' data:` だけを足す。
* `2026-11-30`（仕様 016）: 作ったプログラムのコマンドは、プリセットが決めた `.reifu.jsonc` の `workflow.commands` から読む（shikiban がプリセットごとのコマンドを持たない）。UI からはコマンドの文字列を受け取らず step だけを受け取り、`cmd.exe` に渡せる文字だけの語に限る。開発用のサーバーやアプリは止めるまで動き、インストーラーの作成はログを読みたいので、shikiban の中でログを出さずに外部ターミナルで `cmd /k` にして、終わってもターミナルを残す。
* `2026-11-30`（仕様 015）: Phase 0 の資料は、エージェントがプロジェクトの外を読めないことがあるので `docs/references/` にコピーする。設計書の隣に置き、コミットするかは設計のコミットの一覧で利用者が決める（資料をコミットしない設定は足さない）。最初の指示に足すのは決まった文だけにして、ファイル名をコマンドの引数に入れない（名前に引数を壊す文字があっても起動が安全なまま）。
* `2026-11-30`（仕様 011 §3.1・§3.2）: New の時点ではまだ何を作るかが決まっていないので、プリセットは「Phase 0 で決める」（`minimal`）を勧め、Phase 0 で決めたもの（`recommended_preset`）に設計のコミットのときに切り替える。切り替えは `.reifu.jsonc`・`AGENTS.md`・`.gitignore` などを書き換えるので、「コミット」を 2 回押しにして、切り替えで変わったファイルを確かめてからコミットさせる（1 回でコミットまで進めると、見ていない変更が入る）。
* `2026-11-30`（仕様 013 §3.1・§3.2）: 信頼の確認は、これから使うエージェントだけにする（New のあとは Phase 0 で開くもの、ランの前はその担当）。使わないエージェントまで聞くと、利用者の設定を必要以上に書き換えるため。未信頼のものは 1 つのダイアログでまとめて聞き、登録は `reifu trust` に任せる（shikiban は利用者の設定を自分で書かない）。一部のエージェントの登録に失敗しても、成功したものは戻さず、失敗の理由だけを出してランを始めない。
* `2026-11-30`（仕様 014 §3.1・§3.2）: GUI から選べる制限時間は 60・90・120 分だけにし、無制限は CLI に残す。止まらないランは画面からは区別がつかず、上限のある時間で止めて延ばす方が分かりやすいため。時間切れからの再開は、ネットワークの再開と違って設定を何も変えず、制限時間だけを延ばす。
* `2026-11-30`（仕様 014 §3.4）: ゲートのコマンドはエージェントのサンドボックスの外で動くので、GUI からは承認しない。承認されていなければ始める前に理由と `reifu gate approve` を示し、人がターミナルで中身を見て承認する。
* `2026-11-30`（仕様 019）: 普段の画面は「作る・動かす・止まったら調べる」だけにし、細かい欄は設定の「詳細を表示する」（プロモード）の奥に置く。段階の欄の「次: <ボタン名>」は、実行中に「次: 中止」と出て中止が次の手順に見えたのでやめ、進み具合はランの欄の矢印の図で見せる。フェーズを未完了に戻す操作は、レビューの判定（reifu 022）で未完了のまま進むことがなくなったので置かない。
* `2026-12-01`（仕様 020）: 途中のフェーズからのやり直しは、`--resume`（止まったステップから続ける）では足りない場面がある（フェーズの中身を直したあと、そのフェーズから作り直したい）ので、開始ダイアログで `--from` / `--phase` を選べるようにした。今後も起きそうなので、プロモードではなく普段の画面に置く。
* `2026-12-01`（仕様 021）: 作ったインストーラーを取り出す操作は、shikiban から `.exe` を直接実行せず、Windows の `SHOpenFolderAndSelectItems` でエクスプローラー上に選択表示する。UI にはファイル名と更新日時だけを返し、開くときはプロジェクトから Rust 側で再検出することで任意パス指定を防ぎ、`explorer.exe /select,` のカンマや空白の引数解釈問題も避ける。出力先直下の通常ファイルだけを見ることで、`win-unpacked/` 内の中間バイナリ誤検出も防ぐ。
* `2026-12-29`（仕様 022 §3.1）: reifu 0.20 に合わせて最低バージョンを `0.20.0` に引き上げ、`--skip-completed` を廃止（完了済みを飛ばすのは reifu の既定）、担当の引数を `--agent` に統一した。「フェーズを選んで始める」（`--from` / `--phase`）には `--force` を付け、`--resume` と排他にする。JSON は `agent` を正としつつ、古いラン記録も読めるよう `implementer` / `implement_agent` を serde の alias で受ける。`fake-reifu` も 0.20 の出力に合わせ、廃止された `--skip-completed`・`--implementer` や `--resume --force` をエラーにしてずれをテストで検出する。
* `2026-12-29`（仕様 022 §3.1）: 開始ダイアログの既定は前回の選択や保存済みの `run_defaults.no_review` にかかわらず「レビューなし」（`no_review: true`）にした。レビューするランでは都度レビュー担当を選ぶ運用に合わせ、意図しないレビュー起動を防ぐため。また、段階判定では `runner.phases` が空でなく `pending_phases` が空配列かつ `runner.blocked` が `false` なら、完了台帳を正として最新ランが失敗していても `blocked` にせず（未コミットの変更がなければ）`done` にする。
* `2026-12-29`（仕様 022 §3.2）: bare 構成のリポジトリは `<hub>` 直下に `.reifu.jsonc` がなく、`.bare` フォルダーを持つ。ワークスペース列挙では `<hub>/*` と `<hub>/worktrees/*` のうち、リンク・ジャンクションを経由せず通常の `.git` ファイルと `.reifu.jsonc` の両方を持つフォルダーだけをプロジェクトとして検出し、表示名は登録済みも含めて `<hub 名> / <フォルダー名>` とする。「フォルダーを追加」で `<hub>` を選んだ場合は `main` → `master` → 最初のワークツリーを登録する。
* `2026-12-29`（仕様 022 §3.6）: AI チャットでは、コマンドインジェクションと `.cmd` の文字数・危険文字制限を避けるため、自由な本文は標準入力だけで渡し、書き込み後すぐ閉じる（大きな本文でのパイプ詰まりを防ぐため別スレッドで書く）。Codex のチャットは準備中のダミーとし、UI の無効化に加えて Rust 側でも `chat_unavailable` で断ってプロセスを起動しない。停止時に孫プロセスを残さないよう Windows の Job Object でプロセスツリーごと終了する（ランがない終了時にも動作中のチャットを一括停止する）。また `chat_reset` では会話 ID の削除と同時に世代番号を進め、停止直後に遅れて届いた前のターンの完了が消した会話 ID を書き戻さないようにする。
* `2026-12-29`（仕様 022 §3.6・§3.7 の画面）: 右の列のチャット UI は `ui/src/chat.ts` にまとめ、会話状態を「正規化パス × AI」ごとにメモリ上で保持する。DOM の骨格を一度作ってパーツごとに更新し、入力中のフォーカスと IME 変換を切らさないようにした。また `chat_send` の Promise 解決前に届いたイベントを取りこぼさない `pendingStart` と、完了・リセット済みの古い `turn` を捨てる `minAcceptedTurn` を持たせる。ウィンドウ幅の初期値は 1440px（左 300px・中央残り・右 380px）、1200px 未満では既定で畳み、開くと中央の上にオーバーレイ表示する。
* `2026-12-29`（仕様 023 §3.1〜§3.3・§3.5 IPC）: ワークツリーのグループ検出は git プロセスを起動せず `shikiban-infra::worktree` でメタファイルを読む（64 KiB 上限・1 グループ 100 件上限、Windows のリパースポイント検査を `canonicalize` の前に行い、`.git` と `<common>/worktrees/<id>/gitdir` の相互参照が一致するものだけ採用）。`AppState::relocate_projects` は未登録の仲間ワークツリーが `selected` に残って消えた場合も既定ワークツリーへ付け替える。`get_project_overview` の `worktree` は読み取り専用の `git rev-list --left-right --count` と `git status --porcelain` で算出し、失敗しても概要全体は失敗させない。
* `2026-12-29`（仕様 023 §3.7〜§3.9）: マージとワークツリー削除は `ProjectBusyTracker::try_acquire_pair` で対象と基準ワークツリーの両方を正規化キー順にロックし、実行中のラン・チャット・`reifu ps` がないことを直前に再検査してから行う。マージは検査済みの 40/64 桁コミットハッシュだけを受け取り、衝突検出には作業ツリーを変えない `git merge-tree --write-tree --name-only --no-messages -z` を使う。失敗時に `MERGE_HEAD` が残っていれば `git merge --abort` で戻し、戻せなかった場合はその理由も含めて返す。衝突解消の起動（`PromptKind::ResolveMerge`）は `.cmd` でも安全な ASCII 固定指示に検査済みブランチ名だけを埋め込む。ワークツリー削除は `reifu worktree remove --json --delete-branch --dry-run` の `path` と `branch` が対象と一致したときだけ本実行し、`--force` は付けない。無視ファイル一覧は `.env*` を先頭に並べて中身は読まず、削除後は登録の付け替え（グループの登録が消える場合は基準を登録）・基準選択・メモリ上のチャット会話消去を行う。
* `2026-12-30`: reifu 0.21 で `reifu run` の既定がレビューなしに変わり、`--reviewer` だけを渡すとエラーも出ずレビューが省かれる。既定に頼らず、レビューの有無を `--review` / `--no-review` で必ず明示する（再開を除く）。`--review` は 0.20 にないので最低バージョンを `0.21.0` にした。`fake-reifu` も同じ既定と排他にした。

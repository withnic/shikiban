# Phase 2: エージェント・エディターの起動とファイルツリー（`core::launch`、`infra::exec` / `launch` / `fs`、`ui` のボタン・ツリー・右クリックメニュー）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/001_initial_mvp.md`（本フェーズの担当は §2.5 のうち起動そのもの（「エージェントを起動」・`wt` / `console`・`.cmd`・`command_not_found`・`prompt_args`）、§2.8、§2.10 の子プロセス・パス検査・最初の指示）
* `docs/design/01_project_overview.md`
* `docs/design/02_data_modeling.md`（§1 用語、§2.1 の `prompt_args` と `[prompts]`、§3 コマンドインジェクション・`wt` の `;`・パスの拒否、§5.2 エラー）
* `docs/design/03_architecture.md`（§2.1 `launch` / `exec` / `fs`、§2.2 IPC、§4 子プロセス、§6 最初の指示の ADR）

## 2. 前フェーズからの引き継ぎ

* Phase 1 の出力（完了報告）と `docs/design/` の更新内容を確認してから始める。
* 設定の型・`path_policy`・`FsProbe`・プロジェクト一覧・トースト表示は Phase 1 で実装済み。右側のプロジェクト画面はまだ名前とパスだけ。
* **Phase 1 で用意済みの主な型・API と差し込み口**:
  * `shikiban-core`: `config::{Config, AgentDef, EditorDef, LauncherKind}`、`path_policy::{FsProbe, validate_local_absolute_path, is_within_root, resolve_project_dir, resolve_within_root}`、`state::{AppState, validate_state}`、`error::{ErrorCode, UiError}`。
  * `shikiban-infra`: `fs::{OsFsProbe, is_symlink_or_junction, discover_workspace_projects}`、`store::{ConfigStore, StateStore}`。
  * `src-tauri`: `app::{AppRuntime, ManagedRuntime}`、`error::{CommandResult, lock_error}`、`commands::{get_config, list_projects, add_project, remove_project, select_project}`。
  * `ui`: `api.ts`（`invoke` / `open` の窓口）、`main.ts`（`#project-detail` の `renderDetail` がプロジェクト画面の差し込み口）、`toast.ts`（`formatError` / `showToast`）。
  * セキュリティ上の注意: `is_within_root` は `.` / `..` セグメントを含む未正規化パスを拒否し、`StateStore::load` は UNC や 500 件超過を含む `state.json` を警告付きで初期化する。新規 IPC コマンドも必ず Rust 側で `path_policy` を通すこと。

## 3. 今回の実装タスク

### 3.1 `shikiban-core::launch`

1. `plan_agent(agent, prompt: Option<&str>, resolved_program, cwd, launcher, wt_available) -> Result<LaunchPlan, LaunchError>`。
   * 引数は `command[1..]` → `prompt` があれば `prompt_args`（`{prompt}` を置き換えたもの）。`prompt` があるのに `prompt_args` が空なら `prompt_unsupported`。
   * `resolved_program` は `PATH` / `PATHEXT` で解決済みの絶対パス（解決は infra で行い、ここには結果を渡す）。
   * `.exe` → そのまま。`.cmd` / `.bat` → `cmd.exe /d /c <program> <args>` で包み、引数と `cwd` に 02 §3 の危険文字があれば `unsafe_argument`。
   * `windows_terminal` かつ `wt_available` → `wt.exe -w 0 new-tab --title <エージェント名> -d <cwd> <program> <args...>`。`wt.exe` に渡す要素の `;` は `\;` にする。
   * それ以外 → `console`（新しいコンソールウィンドウ・作業ディレクトリ `cwd`）。
   * `cwd` はプロジェクトの内側であること（`path_policy`）を前提条件として受け、違えば `path_outside_root`。
2. `plan_editor(editor, resolved_program, project)`: 引数は `command[1..]` の後ろにプロジェクトのパス。ウィンドウは出さずに起動する（エディター自身がウィンドウを開く）。`.cmd`（VS Code の `code.cmd` など）は同じ規則で包む。
3. 最初の指示は `PromptKind`（`Phase0` / `AddFeature`）で受け、文字列は `Config.prompts` から引く。任意の文字列を受け取る公開 API を作らない。

### 3.2 `shikiban-infra`

1. `exec`: 実行ファイルの解決（`PATH` / `PATHEXT`、`command[0]` が絶対パスならその存在確認。テストのため `PATH` の値は引数で受けられるようにする）。Phase 3 で reifu / Git にも使う単発の実行の土台（`CREATE_NO_WINDOW`、タイムアウト、stdout / stderr の並行読み取り、stderr の末尾 20 行）もここに作る。
2. `launch`: `wt.exe` の有無の判定と `LaunchPlan` の実行（`console` は `CREATE_NEW_CONSOLE`、待たずに切り離す）。見つからなければ、名前入りの `command_not_found`。
3. `fs::list_dir(project, dir, hidden) -> DirListing`: 1 階層分。フォルダーが先・名前順。`hidden` の名前は除外。2,000 件を超えた分は件数だけ返す。各項目にリンクかどうかと、リンク先がプロジェクトの外かどうか（外なら開けない印）を付ける。`dir` 自体もプロジェクト内であることを確かめる。

### 3.3 `src-tauri`

* IPC コマンド: `launch_agent(agent_id, dir?, prompt?: "phase0" | "add_feature")`（`dir` 省略時はプロジェクトのルート）、`open_in_editor(editor_id)`、`list_dir(dir)`。どれも Rust 側でプロジェクト内かを確かめ、プロジェクトが選ばれていなければ `path_invalid`。

### 3.4 `ui`

1. プロジェクト画面に、エージェントの選択（`new_defaults.agent` を既定）と「エージェントを起動」ボタン、「エディターで開く」（有効なエディターの数だけ）を置く。「Phase 0 開始」「機能追加を始める」は Phase 4 で段階の表示と一緒に置くが、`launch_agent` の `prompt` 引数はこのフェーズで使えるようにしておく。
2. ツリー: プロジェクトのルートから 1 階層ずつ遅延読み込み。展開状態はプロジェクトごとに持つ。「ほか N 件」の表示。プロジェクト外へのリンクは開けない表示。
3. 右クリックメニュー（HTML 製）: フォルダーの上で「<エージェント名> をここで起動」を有効なエージェントの数だけ出す。Esc で閉じる、画面端での位置調整。
4. 起動の成功・失敗をトーストで表示する。

## 4. テスト要件

1. **単体テスト（`shikiban-core::launch`）**
   * `.exe` / `.cmd` / `.bat`、`windows_terminal`（`wt` あり / なし）/ `console`、最初の指示あり / なし、`prompt_args` が `["{prompt}"]` / `["-i", "{prompt}"]` / 空。
   * `;` を含むパス・引数のエスケープ、末尾が `\` のパス（`C:\`）、空白を含むパス。
   * `.cmd` 経由での危険文字（`& | < > ^ % ! " ( )`・改行）の拒否、`.exe` では拒否しないこと、既定の最初の指示 2 つが `.cmd` 経由でも拒否されないこと。
   * プロジェクト外の `cwd` の拒否。エディターの引数の末尾がプロジェクトのパスになること。
2. **結合テスト（`shikiban-infra`）**
   * 実行ファイルの解決: 一時ディレクトリに置いた `.exe` / `.cmd` を `PATH` に入れて解決できること、見つからないときの `command_not_found`（プロセス全体の環境変数は書き換えない）。
   * `console` での起動で作業ディレクトリと引数が渡ること（テストバイナリ自身、または小さなヘルパーを起動し、`cwd` と引数を一時ファイルに書かせる。画面にウィンドウを残さない方法で確かめる）。
   * `exec`: タイムアウト、stderr の大量出力で詰まらないこと、stderr の末尾 20 行。
   * `list_dir`: 隠す名前、並び順、2,000 件上限、プロジェクト外へのジャンクション（`junction` クレート）、プロジェクト外の `dir` の拒否。
3. **セキュリティテスト**
   * IPC の `launch_agent` が最初の指示の種類しか受け取らず、任意の文字列を渡す経路がないこと（型で保証し、`prompt` に未知の値を渡すとエラーになるテスト）。
4. **UI テスト（vitest）**
   * ツリーの展開状態の更新、右クリックメニューの項目の組み立て。
5. **手動確認（できる環境なら）**
   * Claude / Codex / Gemini / Antigravity が Windows Terminal で起動し、作業ディレクトリが合っていること。`prompt` 付きで起動して、最初の指示を受け取った対話モードになること。`agy` の起動コマンドや渡し方が違えば内蔵定義と 03 の ADR を直す。確かめられなければ引き継ぎ事項に書く。

## 5. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* テストで実際の AI エージェント・エディター・Windows Terminal を起動しないこと。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* 判明した設計判断・環境の制約（`wt` の引数の扱い、npm の `.cmd`、各エージェントの最初の指示の渡し方など）は `docs/design/` に反映し、`docs/specs/001_initial_mvp.md` の該当項目を `- [x]` にする。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 6. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の結果（できなかった項目を含む）
* 次フェーズへの引き継ぎ事項（`exec` の API、プロジェクト画面の差し込み口）

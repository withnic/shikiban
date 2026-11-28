# Phase 4: 新規作成・導入、Phase 0 と機能追加の開始、設計のコミット（`ui::new_project` / `commit_dialog`、`src-tauri::commands`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/001_initial_mvp.md`（本フェーズの担当は §2.4、§2.5 の「Phase 0 開始」「機能追加を始める」「前面に戻ったときの取り直し」、§2.6）
* `docs/design/01_project_overview.md`（§2 全体ワークフロー）
* `docs/design/02_data_modeling.md`（§2.2 の `new_defaults`、§3 の新しいプロジェクトの名前・プリセット・コミットメッセージ、§4.1 新規作成・導入、§4.2 段階、§4.3 操作の状態）
* `docs/design/03_architecture.md`（§2.2 IPC、§4 ファイル操作境界）

## 2. 前フェーズからの引き継ぎ

* Phase 3 の出力と `docs/design/` の更新内容を確認してから始める。
* 起動（`launch_agent` の `prompt` 引数を含む）は Phase 2、reifu・Git クライアントと段階の判定・表示は Phase 3 で実装済み。段階の「次にやること」のうち、このフェーズの担当のボタンは表示だけになっている。
* **Phase 3 で用意済みの主な型・API と差し込み口**:
  * `shikiban-core::reifu`: `args_preset_list` / `args_new` / `args_init` / `args_status` / `args_sync` / `args_link` / `args_run`、`LinkAction`、`RunOptions`、`Preset`、`SetupReport`、`StatusReport`、`SyncReport`、`LinkCommandReport`、`RunEvent`、`parse_*`、`classify_exit_code`。
  * `shikiban-core::git`: `GitOp`（`Init` / `StatusPorcelain` / `RevParseHead` / `AddAll` / `Commit` のみ公開）、`GitStatusEntry`、`validate_commit_message`、`build_git_args`、`parse_porcelain_z`。
  * `shikiban-core::stage`: `Stage`、`NextActionKind`、`StageInfo`、`StageInput`、`determine_stage`。
  * `shikiban-infra::exec`: `ProjectBusyTracker` / `ActiveOp` / `BusyLease`（`ReifuClient` と `GitClient` で共有）。
  * `shikiban-infra::reifu_client`: `ReifuClient`（`preset_list` / `new_project` / `init_project` / `status` / `sync` / `link`、`with_timeouts` / `with_extra_env`）、`resolve_reifu` / `resolve_reifu_with_env`。
  * `shikiban-infra::git_client`: `GitClient`（`init` / `status_porcelain` / `has_head_commit` / `add_all` / `commit`、`with_timeout` / `with_extra_env`）、`resolve_git` / `resolve_git_with_env`。
  * `crates/fake-reifu`: `FAKE_REIFU_SCENARIO`（`ok` / `warnings` / `sync_drift` / `link_issues` / `status_*` / `bad_json` / `fail` / `hang` / `delay` / `heavy_stderr` / `heavy_stderr_fail`）と `FAKE_REIFU_ARGS_FILE` で引数検証可能。
  * `ui/src/reifu_panel.ts` & `ui/src/main.ts`: 段階 `design_pending` の「Phase 0 開始」、`done` の「機能追加を始める」（`prompt_args` 空時の無効化と理由表示を含む）、およびウィンドウ `focus` 時の自動状態更新は実装済み。`buildActionButton` / `StageSlotCallbacks` に `init_reifu` / `git_init` / `commit_design` のハンドラーを差し込めば段階ボタンを有効化できる。また `project_view.ts` に `.reifu.jsonc` があるとき任意の段階から「機能追加を始める」を呼ぶ入口を足す。

## 3. 今回の実装タスク

### 3.1 新規作成・導入（02 §4.1）

1. IPC コマンド: `list_presets`、`preview_setup({ kind: new | init, parent?, name?, dir?, preset })`、`apply_setup(同じ引数)`、`git_init(project)`。
   * Rust 側で 02 §3 の検査（親フォルダーの実在・名前の規則・作成先が存在しないこと・`init` の対象の実在・プリセットが一覧にあること）をしてから reifu を呼ぶ。
   * `apply_setup` は reifu の成功後、Git リポジトリでなければ `git init` を実行し、プロジェクトを登録・選択して、`new_defaults`（親フォルダー・プリセット）を保存する。`git init` が失敗しても登録はして、エラーと「Git を初期化」を返す。
2. `ui/src/new_project.ts`: 「New」と「reifu を導入」のダイアログ（`input` → `preview` → `applying` → `done` / `error`）。親フォルダーはフォルダー選択ダイアログで選ぶ。入力の検査は UI でもして、通るまで「確認」を無効にする（最終判定は Rust 側）。`preview` では作られるファイル・変更・警告を表示する。
3. 段階 `not_reifu` の「reifu を導入」と、`no_git` の「Git を初期化」をつなぐ。

### 3.2 Phase 0・機能追加の開始

1. 段階 `design_pending` の「Phase 0 開始」と、`done` の「機能追加を始める」を、エージェントの選択（`new_defaults.agent` を既定にし、選び直したら保存）とあわせて置く。押したら `launch_agent(agent_id, None, prompt)` を呼ぶ。`prompt_args` がないエージェントはボタンを無効にして理由を出す。
2. 「機能追加を始める」は段階が `done` 以外でも、プロジェクト画面のメニューから実行できるようにする（`.reifu.jsonc` があるとき）。
3. ウィンドウが前面に戻ったとき（`focus` イベント）に、選んでいるプロジェクトの段階を取り直す。

### 3.3 設計のコミット

1. IPC コマンド: `commit_preview(project)`（`git status --porcelain` の一覧）と `commit_apply(project, message)`（`git add -A` → `git commit`）。
2. `ui/src/commit_dialog.ts`: 一覧（状態とパス）とコミットメッセージ（既定 `docs: add design and phases`。編集可）を表示し、「コミット」で実行する。一覧が空なら「コミットするものがありません」。Git のエラー（`user.name` 未設定など）は stderr の末尾をそのまま見せる。
3. 段階 `uncommitted` の「設計をコミット」をつなぐ。コミット後は段階を取り直す。

## 4. テスト要件

1. **単体テスト**
   * 新規作成・導入の入力検査（名前の規則・予約名・既存のフォルダー・プリセットの一覧外）と、`preview` / `apply` のための reifu の引数。
   * `new_defaults` の更新規則。
2. **結合テスト（`fake-reifu` と一時ディレクトリの本物の `git`）**
   * `apply_setup(new)` で `fake-reifu` が受け取った引数・`git init` の実行・登録・選択・`new_defaults` の保存。
   * `apply_setup(init)` で、すでに Git リポジトリなら `git init` しないこと。
   * `git init` の失敗（`git_path` を存在しない exe にするなど）でも登録され、エラーが返ること。
   * `commit_preview` → `commit_apply` で、一時リポジトリにコミットができること。
3. **セキュリティテスト**
   * 作成先が既存のフォルダー・UNC・予約名のときに reifu を呼ばないこと（`fake-reifu` の引数ファイルが作られないことで確かめる）。
   * 「Phase 0 開始」で渡る最初の指示が設定の `[prompts].phase0` であり、UI から別の文字列を渡せないこと。
4. **UI テスト（vitest）**
   * 新規作成ダイアログの状態遷移と入力検査、コミットダイアログの表示データの組み立て。
5. **手動確認（できる環境なら）**
   * 一時的な親フォルダーで「New → Phase 0 開始」まで通し、Windows Terminal で Phase 0 の対話が始まることを確かめる（対話は途中で終えてよい。作った試験用プロジェクトはリポジトリの外に置き、確認後に片付ける）。

## 5. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* テストで本物の reifu や AI エージェントを起動しないこと。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力・試験用プロジェクトを残さない。
* 判明した設計判断・環境の制約は `docs/design/` に反映し、`docs/specs/001_initial_mvp.md` の該当項目を `- [x]` にする。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 6. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の結果（できなかった項目を含む）
* 次フェーズへの引き継ぎ事項（段階 `ready` / `blocked` / `running` のボタンの差し込み口、未解決の課題）

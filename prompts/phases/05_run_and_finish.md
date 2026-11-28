# Phase 5: run の開始・進み具合・中止、設定画面、終了確認と仕上げ（`core::reifu` のリデューサー、`infra::reifu_client` のラン、`src-tauri::runs`、`ui::run_view` / `settings`、README）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/001_initial_mvp.md`（本フェーズの担当は §2.7 の run 関連、§2.2 の設定画面、§2.3 の「実行中の印」、§3 の手動 E2E。残っている未チェック項目すべて）
* `docs/design/01_project_overview.md`
* `docs/design/02_data_modeling.md`（§2.1 設定、§2.2 の `run_defaults`、§2.3 の `RunEvent`、§4.3 操作の状態・中止・終了時の確認）
* `docs/design/03_architecture.md`（§2.1 `runs`、§6 ランの寿命の ADR）
* reifu の `RunEvent` の仕様（`docs/reference/reifu_cli.md` の「`RunEvent` の NDJSON スキーマ」。プロジェクト外のファイルは読まない）

## 2. 前フェーズからの引き継ぎ

* Phase 4 の出力と `docs/design/` の更新内容を確認してから始める。
* `reifu_client` の単発の操作・`fake-reifu` の run のシナリオ（Phase 3）、段階の表示とボタンの差し込み口（Phase 3・4）は実装済み。
* **Phase 3 で用意済みの run 向け土台**:
  * `shikiban-core::reifu`: `RunOptions`、`args_run`、`RunEvent` / `RunEventType` / `PhaseStatus` / `RunPlan` / `RunState` / `PhaseRunRecord`、`parse_run_event_line`（`schema_version == 1` 検査・未知 `type` / `status` の `Other` フォールバック）、`classify_exit_code(ReifuCommandKind::Run, ...)`。
  * `shikiban-infra::exec::ProjectBusyTracker`: `ActiveOp::Run` バリアントと `is_running(project_dir)` が用意済み（`ReifuClient::is_project_running` 経由で `get_project_status` の `Stage::Running` 判定へ接続済み）。
* **Phase 4 で用意済みの差し込み口**:
  * `ui/src/reifu_panel.ts` の `buildActionButton` は `start_run` / `resume_run` / `cancel_run` をまだ表示だけにしている。`StageSlotCallbacks.onSetupAction(kind)`（`main.ts` の `rerenderStageSlotOnly`）に分岐を足せば有効化できる。
  * ダイアログの部品は `ui/src/dialog.ts`（`openDialog` / `dialogButton` / `dialogText` / `dialogField`）。IPC の重い処理は `src-tauri::commands::run_blocking` で `spawn_blocking` に逃がしている。
  * Git 操作の IPC は `project_git_context` で選択中のプロジェクトに限定している。ラン系の IPC も同じ方針で選択中のプロジェクトだけを対象にする。
  * `crates/fake-reifu`: `run` サブコマンド用に `ok`、`run_blocked`、`run_cancel_on_eof`、`run_hang_on_eof`、`schema_v2`、`--dry-run`（`run_plan`）シナリオを用意済み。

## 3. 今回の実装タスク

### 3.1 ラン

1. `core::reifu` にランの表示状態のリデューサーを足す: `RunEvent` の列から、フェーズの一覧と進み具合（i / N）・現在のステップと担当・経過時間・最後のハートビート・ログの末尾（最大 500 行）・終端の結果を作る。`--resume` で `step_started` が出ない列にも対応する。
2. `infra::reifu_client` にランを足す: stdin をパイプにして起動し、stdout を 1 行ずつ `RunEvent` として読んでコールバックに渡し、stderr は並行して読み続ける。中止は stdin を閉じる。10 秒で終わらなければ強制終了する（テストで短く差し込めるようにする）。1 つのプロジェクトにつきランは 1 つまで（`busy`）。
3. `src-tauri::runs`: 実行中のランの一覧。IPC コマンド `reifu_run_start(options)` / `reifu_run_cancel(project)`、イベント `reifu-run-event`（ラン自身のプロジェクト付き）。選んでいるプロジェクトが変わってもランは止めない。終端でプロジェクトの段階を取り直す。
4. `ui/src/run_view.ts`: 段階 `ready` / `blocked` の「run 開始」から開く設定（実装担当・レビュー担当（なし / 実装担当と同じ / 別）・`--resume`（中断したランがあれば既定で ON）・`--allow-dirty`（確認付き）・`--notify`）。担当の選択肢は `status` の `runner.agents` から出し、`available = false` のものは選べない表示にする。前回の選択は `run_defaults` に保存する。実行中は進み具合・ログの末尾・「中止」を表示し、プロジェクト一覧に実行中の印を出す。

### 3.2 設定画面

1. メイン画面の歯車から設定画面を開く。項目: ワークスペースフォルダー（追加・削除）、起動先（Windows Terminal / コンソール）、reifu と Git のパス（空なら PATH）、ツリーで隠す名前、エージェントとエディターの有効 / 無効。エージェント・エディター・最初の指示の追加や編集は「設定ファイルを開く」（既定のアプリで `config.toml` を開く。ファイルがなければ現在の設定を書き出してから開く）で行う。「再読み込み」も置く（ファイル監視はしない）。
2. IPC コマンド `save_config` / `reload_config`: Rust 側で `parse_config` と同じ検証をしてから保存し、成功したら再起動なしで反映する。設定ファイルが壊れている状態のあいだは保存を拒否し、その理由を画面に出す。

### 3.3 終了

* 実行中のランがある状態でウィンドウを閉じようとしたら、確認ダイアログ（「ランを中止して終了」/「キャンセル」）を出す。終了するときはランの stdin を閉じ、終わるのを最大 10 秒待つ。

### 3.4 仕上げ

1. `README.md` を作る: 概要、動作環境（Windows・WebView2・Git・reifu・Windows Terminal 推奨）、ビルド手順（`npm ci` → `npm run tauri build`）、使い方（01 §2 の全体ワークフロー）、設定ファイルの説明（02 §2.1 の例と各キー）、エージェント・エディターの足し方（例: Cursor を `[[editors]]` で足す）、既知の制約（Windows のみ、外部ターミナル、UNC 非対応、ランは shikiban を閉じると中止）。
2. `npm run tauri build`（バンドルあり）で NSIS インストーラーが作られることを確かめる。
3. `docs/specs/001_initial_mvp.md` の全項目を見直し、満たしたものを `- [x]` にする。満たせなかった項目は理由を書いて残す。§3 の手動 E2E は、確かめられたものだけを `- [x]` にし、残りを引き継ぎ事項に書く。
4. `docs/design/01〜03` を実装に合わせて最新にする（ADR に今回の判断を追記）。

## 4. テスト要件

1. **単体テスト**
   * ランのリデューサー: 正常完了、`blocked`、中止（`context canceled`）、タイムアウト（`context deadline exceeded`）、`--resume` で `step_started` がない列、`run_plan`、未知の `type`、ログ 500 行の上限。
   * `run` の引数（担当の 3 通り・各オプション）、`run_defaults` の更新規則。
   * 設定画面の入力値から `Config` を作る処理と `save_config` の検証（不正値の拒否、壊れた設定ファイルがあるときの拒否）。
   * 終了時の確認が要るかどうかの判定。
2. **結合テスト（`fake-reifu`）**
   * ランのイベント列の受け取り（順序と内容）、stdin を閉じての中止、強制終了（時間を短く差し込む）、壊れた出力・`schema_version: 2` での中止、非ゼロ終了、stderr の大量出力で詰まらないこと、同じプロジェクトでの `busy`、別のプロジェクトでは同時に動かせること。
   * `save_config` → `reload_config` で同じ設定になること、反映が再起動なしで行われること（反映の通知を受け取れる形にして確かめる）。
3. **UI テスト（vitest）**
   * ラン表示の組み立て（UI 側にリデューサーや整形を持つ場合）、run 設定ダイアログの選択肢（`available = false` の扱い）、設定フォームの検証。
4. **回帰**
   * これまでの全テストが通ること。

## 5. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build`（バンドルあり）、`reifu hook verify`、`reifu link --check` がすべて通ること。
* テストで本物の reifu や AI エージェントを起動しないこと。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力・ビルド成果物（インストーラーなど）をリポジトリに残さない。
* `docs/design/` と `docs/specs/001_initial_mvp.md` が実装と一致していること。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 6. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* `docs/specs/001_initial_mvp.md` の未チェック項目と理由
* 手動 E2E で確かめたことと、ユーザーに確かめてほしいこと
* 次の機能追加の候補（IDE ウィンドウへの吸着と開いているフォルダーの自動検出、内蔵ターミナル、macOS 対応など。`prompts/add_feature.md` で扱う）

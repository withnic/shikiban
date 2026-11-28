# Phase 3: reifu・Git クライアント、status / sync / link の UI、段階の判定（`crates/fake-reifu`、`core::reifu` / `git` / `stage`、`infra::reifu_client` / `git_client`）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/001_initial_mvp.md`（本フェーズの担当は §2.7 のうち status / sync / link / busy / タイムアウト、§2.5 の段階の表示、§2.10 の Git の操作の制限）
* `docs/design/01_project_overview.md`
* `docs/design/02_data_modeling.md`（§2.3 reifu の出力、§2.4 Git の出力、§4.2 段階、§4.3 操作の状態、§5.2 エラー）
* `docs/design/03_architecture.md`（§2.1 `reifu` / `git` / `stage` / `reifu_client` / `git_client`、§4 子プロセス・Git の操作の制限）
* `docs/reference/reifu_cli.md`（reifu の仕様の抜粋。これを正とする）: 終了コード、「コンパニオンから CLI を呼び出す」、コンパニオン API のレスポンス、列挙値（`RunSummary.status` が取りうる値を含む）、`RunEvent` の NDJSON スキーマ。プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。

## 2. 前フェーズからの引き継ぎ

* Phase 2 の出力と `docs/design/` の更新内容を確認してから始める。
* `infra::exec`（実行ファイルの解決と単発の実行の土台）は Phase 2 で実装済み。
* **Phase 2 で用意済みの主な型・API と差し込み口**:
  * `shikiban-core::launch`: `PromptKind`（`Phase0` / `AddFeature`）、`LaunchMode`、`LaunchPlan`、`LaunchError`、`Launcher` trait、`plan_agent`、`plan_editor`、`contains_cmd_unsafe_chars`、`is_batch_script`、`escape_wt_arg`。
  * `shikiban-infra::exec`: `ExecRequest`、`ExecOutput`、`ExecError`、`STDERR_TAIL_LINES`（20）、`resolve_executable`、`resolve_executable_with_env`、`run_command`（`CREATE_NO_WINDOW`・タイムアウト・stdout/stderr 並行読み取り・孫プロセスによるパイプ残存対策の猶予付き回収）、`stderr_tail`。
  * `shikiban-infra::launch`: `OsLauncher`（`wt.exe` 経由の `.cmd` は `call` 挿入、`Console` / `DetachedGui` の `.cmd` は `%SystemRoot%\System32\cmd.exe` + 二重引用 + `; , =` クォート）。
  * `shikiban-infra::fs`: `DirEntry`、`DirListing`、`MAX_TREE_ENTRIES`（2,000）、`list_dir`。
  * `src-tauri::commands`: `launch_agent`、`open_in_editor`、`list_dir`（すべて `path_policy` 検証済み）。
  * `ui`: `project_view.ts` 内に `#project-stage-slot`（段階・次にやることの差し込み口）と `#project-reifu-slot`（reifu パネルの差し込み口）を用意済み。`api.ts` の `launchAgent(agentId, dir?, prompt?)` は `PromptKind` 渡しに対応済み。
  * 実機の手動確認（実際の Claude / Codex / Gemini / Antigravity の Windows Terminal 起動・`prompt` 付き対話モード起動）は自動化テストから除外しているため、最終 E2E（`docs/specs/001_initial_mvp.md` §3）で確認すること。

## 3. 今回の実装タスク

### 3.1 `crates/fake-reifu`（テスト専用）

* workspace に追加する。環境変数（例: `FAKE_REIFU_SCENARIO`）で、`preset list` / `new` / `init` / `status` / `sync` / `link` / `run --stream-json` の決まった出力と終了コードを返す。シナリオ: 正常、警告あり、`link --check` の Exit 3、`status` の各段階（未導入・Git なし・フェーズなし・未コミット・実装待ち・停止・完了）、`run` のイベント列（Phase 5 で使う。正常完了・`blocked`・stdin の EOF で中止）、壊れた JSON、`schema_version: 2`、応答しない（タイムアウト用）、stderr への大量出力。
* 受け取った引数を検証用に一時ファイルへ書けるようにする。配布物（Tauri のバンドル）には含めない。

### 3.2 `shikiban-core`

1. `reifu`: 引数の組み立て（`preset list --json`、`new|init <dir> --preset <p> [--dry-run] --json`、`status <dir> --json`、`sync <dir> [--dry-run] --json`、`link <dir> [--check | --force] --json`、`run <dir> --implementer <a> [--reviewer <b> | --no-review] [--resume] [--allow-dirty] [--notify] --stream-json --cancel-on-stdin-eof`）。エージェント名は reifu の規則（`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`）で検査する。型と解析（`Preset`、`SetupReport`、`StatusReport`（`runner` を含む）、`SyncReport`、`LinkCommandReport`、`RunEvent`）。未知のフィールドは無視、未知の `type` は `Other`、`schema_version` が 1 以外は `reifu_bad_output`。終了コードの意味づけ（`0` 成功、`2` は結果としてのドリフト / 衝突 / 安全停止、`link --check` の `3` は問題あり、それ以外は `reifu_failed`）。
2. `git`: 引数の組み立て（`init`、`status --porcelain=v1 -z --untracked-files=all`、`rev-parse --verify HEAD`、`add -A`、`commit -m <message>`）だけを公開する。`porcelain -z` の解析。コミットメッセージの検査（02 §3）。
3. `stage`: 02 §4.2 の段階の判定と「次にやること」。入力は `.reifu.jsonc` の有無・`StatusReport`・実行中のランの有無。reifu の実装で確かめた `RunSummary.status` の値に合わせ、02 §4.2 を直す。

### 3.3 `shikiban-infra`

1. `reifu_client`: reifu の実行ファイルの解決（`general.reifu_path`、空なら `PATH`）、見つからなければ `reifu_not_found`。単発の操作は `exec` の上に作る（タイムアウトは `new` / `init` が 60 秒、他は 30 秒。テストで短く差し込めるようにする）。同じプロジェクトで単発の操作が重なったら `busy`（`status` は除く）。ランの起動と管理は Phase 5 で足すので、拡張しやすい形にしておく。
2. `git_client`: Git の実行ファイルの解決（`general.git_path`、空なら `PATH`）、見つからなければ `git_not_found`。`core::git` の引数だけで実行する。

### 3.4 `src-tauri`

* IPC コマンド: `get_project_status`（`status --json` と段階・次にやることを返す。reifu / Git が見つからなければその印）、`reifu_sync(apply: bool)`、`reifu_link(mode: check | repair | force)`。

### 3.5 `ui`

1. プロジェクト画面の上部に、段階と「次にやること」の表示を置く（ボタンは、このフェーズで実装済みの操作だけを有効にし、Phase 4・5 のものは表示だけ）。
2. reifu パネル: 状態の要約（リンク・各エージェントの同期・フェーズ数・Git の状態・最新ラン）と更新ボタン。`.reifu.jsonc` がなければ「reifu 未導入」。
3. `sync`: dry-run の変更点と警告を表示 → 「適用」で適用。警告（フックコマンドの変更など）は目立つように出す。
4. `link`: 検査結果の表示 → 「修復」、確認付きの「強制再構築」。
5. 各操作の後に `status` を取り直す。

## 4. テスト要件

1. **単体テスト（`shikiban-core`）**
   * reifu の引数の組み立て（全オプションの組み合わせ、不正なエージェント名の拒否）と解析（reifu の仕様にある JSON 例、未知のフィールド、未知の `type`、`schema_version: 2`、壊れた行）、終了コードの意味づけ。
   * Git の引数の組み立てと `porcelain -z` の解析（スペース・日本語・改名を含むパス）、コミットメッセージの検査。
   * `stage`: 02 §4.2 の全行と、複数の条件が重なったときの優先順。
2. **結合テスト（`shikiban-infra`）**
   * `reifu_client` を `fake-reifu` で: `preset list` / `new` / `init`（dry-run を含む）/ `status` / `sync --dry-run`（警告あり）/ `sync` / `link --check`（Exit 3 でも結果を読める）/ `link --force` の引数と結果、壊れた出力、非ゼロ終了、タイムアウト、stderr の大量出力で詰まらないこと、同じプロジェクトでの `busy`、reifu が見つからないとき。
   * `git_client` を一時ディレクトリと本物の `git` で: `init` → ファイル作成 → `status` → `add -A` → `commit` → `rev-parse`。`user.name` / `user.email` は環境変数（`GIT_AUTHOR_NAME` など）で渡し、グローバル設定を変えない。`git` がない環境では失敗させて理由を出す。
3. **セキュリティテスト**
   * `core::git` が `push` / `reset` / `checkout` / `clean` などの引数を組み立てる手段を公開していないこと（公開 API の一覧をテストで固定する）。
   * コミットメッセージに `"`・`&`・改行を含めても、シェルを通らず 1 つの引数として渡ること（`git log` で確かめる）。
4. **UI テスト（vitest）**
   * 段階から「次にやること」の表示を作る処理、reifu パネルの要約の組み立て。
5. **手動確認（できる環境なら）**
   * reifu 導入済みのこのリポジトリ自身で `reifu status . --json` / `reifu sync . --dry-run --json` / `reifu link . --check --json` を確かめる（適用はしない）。

## 5. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* テストで本物の reifu や AI エージェントを起動しないこと（Git だけは一時ディレクトリで本物を使う）。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* 判明した設計判断・環境の制約（reifu の出力の想定外の点、`RunSummary.status` の値など）は `docs/design/` に反映し、`docs/specs/001_initial_mvp.md` の該当項目を `- [x]` にする。reifu 側に直すべき点があれば、reifu のリポジトリや `docs/reference/reifu_cli.md` は触らず引き継ぎ事項に書く。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 6. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果
* 手動確認の結果（できなかった項目を含む）
* 次フェーズへの引き継ぎ事項（`reifu_client` / `git_client` の API、段階の表示の差し込み口、`fake-reifu` のシナリオ一覧）

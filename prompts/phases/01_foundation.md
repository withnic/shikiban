# Phase 1: プロジェクト骨格・Tauri 最小アプリ・設定と状態・プロジェクト一覧

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`（行動規範・UTF-8/LF・3 段階エスカレーション修復ループ・テスト改ざん禁止）
* `docs/specs/001_initial_mvp.md`（本フェーズの担当は §2.1、§2.2 の型・検証・保存（設定画面は Phase 5）、§2.3、§2.9）
* `docs/design/01_project_overview.md`
* `docs/design/02_data_modeling.md`（§1 用語、§2.1 設定、§2.2 状態、§3 バリデーション、§5 エラー）
* `docs/design/03_architecture.md`（§1 スタック、§2 依存方向、§3 ディレクトリ構成、§4 Tauri の権限）

## 2. 前フェーズからの引き継ぎ

* 初回フェーズ。リポジトリには reifu の雛形（`AGENTS.md`、`.reifu.jsonc`、`docs/`、`prompts/`）だけがある。
* `.reifu.jsonc` の `sandbox.network_access` は `true` にしてあり、依存の取得にネットワークを使える。

## 3. 今回の実装タスク

### 3.1 骨格

1. ルートに Cargo workspace（`Cargo.toml`）を作る。メンバーは `crates/shikiban-core`、`crates/shikiban-infra`、`src-tauri`。edition 2021、`resolver = "2"`。共通の依存は `[workspace.dependencies]` にまとめる。
2. ルートに `package.json` / `tsconfig.json` / `vite.config.ts` を作る。Vite の `root` は `ui/`、出力は `dist/`。依存は `typescript`、`vite`、`vitest`、`@tauri-apps/cli`、`@tauri-apps/api`、`@tauri-apps/plugin-dialog`。スクリプトは `dev` / `build` / `typecheck`（`tsc --noEmit`）/ `test`（`vitest run`）/ `tauri`。
3. 依存はその時点の最新の安定版を正確なバージョンで指定し、`Cargo.lock` と `package-lock.json` を作る（コミット対象）。
4. `.reifu.jsonc` を更新して `reifu sync` で反映する。
   * `workflow.stack` / `workflow.linter` / `workflow.commands` を 03 §1・§5 に合わせる。
   * `workflow.require_files`: `["Cargo.toml", "package.json"]`
   * `workflow.verify_steps`: `["cargo","fmt","--all","--check"]`、`["cargo","clippy","--workspace","--all-targets","--","-D","warnings"]`、`["cargo","test","--workspace"]`、`["npm","run","typecheck"]`、`["npm","test"]`
   * `workflow.gitignore`: `/target`、`/node_modules`、`/dist`
   * `permissions.allow_commands` に、`cargo build *` / `cargo test *` / `cargo fmt *` / `cargo clippy *` / `cargo tree *` / `npm run *` / `npm test*` / `npm install*` / `npm ci*` / `git status*` / `git diff*` / `git log*` を足す。`deny_commands` は変えない。
   * `AGENTS.md` の「Development commands」を同じ内容に更新し、`reifu link --check` が通ることを確かめる。

### 3.2 `shikiban-core`（IO なし・プロセス起動なし）

1. `config`: 02 §2.1 の型（`Config` / `General` / `Tree` / `Prompts` / `AgentDef` / `EditorDef` / `LauncherKind`）。
   * 内蔵のエージェント 4 つ・エディター 3 つ・最初の指示 2 つの既定値。
   * `parse_config(text: &str) -> Result<Config, ConfigError>`: TOML の解析 → 内蔵定義とのマージ（同じ `id` は置き換え、新しい `id` は追加、順は内蔵 → 追加）→ 02 §3 のバリデーション。実在確認が必要な項目（`reifu_path` / `git_path` / `workspace_dirs`）は、`FsProbe` trait（このフェーズで定義する）を引数で受けて確かめる。
   * `ConfigError` には、TOML の構文エラーなら行番号と列、バリデーションエラーならキーのパス（例: `agents[3].prompt_args[0]`）を入れる。
   * `serialize_config(&Config) -> String`（設定画面の保存で使う。内蔵定義と同じものは書き出さなくてよい）。
2. `state`: 02 §2.2 の型。`projects` の追加・更新（キーは正規化済みの `path`、500 件の上限）、`last_opened_at` の更新、一覧の並び（登録済み → ワークスペースで見つけた未登録のもの）。時刻は引数で受ける。
3. `path_policy`: 絶対パスかどうか、UNC（`\\`・`\\?\UNC\`）の拒否、正規化済みパスどうしのプロジェクト内判定（大文字小文字を区別しない、区切りの境界で比較し `C:\foo` と `C:\foobar` を混同しない）、新しいプロジェクト名の検査（02 §3）。
4. `error`: UI に返すエラー（02 §5.2）の `code` の列挙と、`{ code, message }` へのシリアライズ。

### 3.3 `shikiban-infra`

1. `store`: `ConfigStore` / `StateStore`。保存先ディレクトリを引数で受ける（既定は `%APPDATA%\shikiban\`。解決はアプリ側で行う）。
   * 読み込み: ファイルがなければ既定値。設定が壊れていれば `Err` を返し、呼び出し側は既定値で動く。状態が壊れていれば警告を返して空の状態にする。
   * 保存: 同じディレクトリの一時ファイルに書き、`fsync` してから置き換える。設定が壊れている状態のあいだは、設定の保存を拒否する。UTF-8（BOM なし）・LF。
2. `fs`: `FsProbe` の実装（`dunce::canonicalize`）と、`workspace_dirs` の直下で `.reifu.jsonc` を持つフォルダーの列挙（シンボリックリンク・ジャンクションは辿らない）。

### 3.4 `src-tauri`（最小アプリ）

1. `tauri.conf.json`: 識別子 `dev.shikiban.app`、`productName` は `shikiban`。メインウィンドウ 1 つ（通常のウィンドウ、最小サイズ 900x600）。CSP は `default-src 'self'`。バンドルは NSIS。
2. `capabilities/default.json`: `core:default` と `dialog:allow-open` だけ。
3. プラグイン: `tauri-plugin-single-instance`（2 つ目の起動では既存のウィンドウを前面に出し、2 つ目は終了コード 0 で終わる）、`tauri-plugin-dialog`。
4. 起動時に `ConfigStore` / `StateStore` を読み、結果をアプリの状態に持つ。設定が壊れていたら既定値で動き、`get_config` の応答にエラーを含める。
5. IPC コマンド: `get_config`、`list_projects`、`add_project`（フォルダー選択ダイアログ → `path_policy` で検査 → 登録）、`remove_project`、`select_project`（`last_opened_at` と `selected` を更新）。
6. アイコンは `src-tauri/icons/` に用意する（簡単な図形の SVG から `npm run tauri icon` で作ってよい。使わない生成物は残さない）。
7. 致命的な初期化の失敗は終了コード 1 で終わる（02 §5.1）。

### 3.5 `ui`

* `ui/index.html`、`ui/src/main.ts`、`ui/src/api.ts`（上の IPC コマンドの型付きラッパー）、`ui/src/projects.ts`（左側のプロジェクト一覧: 名前とパス、「見つからない」の表示、「フォルダーを追加」「一覧から外す」）、`ui/src/toast.ts`（エラーの `code` ごとの日本語の文言とトースト表示）。
* 右側は、選んだプロジェクトの名前とパスだけを表示する（中身は Phase 2 以降）。設定の読み込みエラーがあれば上部に表示する。UI の文言は日本語。

## 4. テスト要件

1. **単体テスト（`shikiban-core`）**
   * 既定値: 内蔵のエージェント 4 つ・エディター 3 つ・最初の指示 2 つが 02 §2.1 どおり。
   * マージ: 同じ `id` の置き換え、追加、`enabled = false`、並び順。
   * バリデーション: 02 §3 の各規則の正常系と異常系（`id` の形式と重複、`name` の長さと制御文字、`command` の空配列と制御文字、`prompt_args` の `{prompt}` の回数と未知の `{...}`、`[prompts]` の長さ、`reifu_path` の相対パス、`workspace_dirs` の個数と UNC）。エラーにキーのパスまたは行番号が入ること。
   * `projects`: 追加・重複・上限・並び。`path_policy`: 相対パス、UNC、`\\?\UNC\`、プロジェクトそのもの、子、`C:\foo` と `C:\foobar`、大文字小文字、予約名（`CON`・`nul.txt` など）、末尾の `.`。
   * `serialize_config` → `parse_config` で元に戻る。
2. **結合テスト（`shikiban-infra`、`tempfile` を使い、実際の `%APPDATA%` には書かない）**
   * 設定・状態がないときの既定値、壊れた設定で `Err` になりファイルが変わらないこと、壊れた状態で空になること、保存後に読み直して同じになること、保存後に一時ファイルが残らないこと、BOM なし・LF。
   * ワークスペースの列挙: `.reifu.jsonc` を持つ直下のフォルダーだけが出ること、孫は出ないこと、ジャンクションを辿らないこと。
3. **セキュリティテスト**
   * 制御文字を含む設定値の拒否、壊れた設定ファイルを上書きしないこと、UNC のプロジェクトを登録できないこと。
4. **UI テスト（vitest）**
   * プロジェクト一覧の表示データの組み立て、エラーの文言の整形。

## 5. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify`、`reifu link --check` がすべて通ること。
* `cargo tree -p shikiban-core` に `tauri` が出てこず、`shikiban-core` のコードにファイル IO・プロセス起動がないこと。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力・使わない生成物（アイコンの余分なサイズなど）を残さない。`target/`・`node_modules/`・`dist/` はコミット対象にしない。
* 判明した設計判断・環境の制約は `docs/design/` に反映し、`docs/specs/001_initial_mvp.md` の該当項目を `- [x]` にする。
* コミットは実行環境（`reifu run` など）が行うので、このフェーズでは自分でコミットしない。

## 6. 完了時の出力

* 変更・追加したファイルの一覧
* 各検証コマンドの結果（通過 / 失敗と件数）
* 次フェーズへの引き継ぎ事項（作った型と API の要点、UI の差し込み口、未解決の課題、手動確認が必要な点）

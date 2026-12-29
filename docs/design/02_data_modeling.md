# 02_data_modeling — shikiban

> 記入ガイド: 常に最新のデータ設計・ドメイン用語・永続化仕様を保つ正本。開発中に判明したドメインルールや制約もここへ追記して育てる。

## 1. ドメイン用語・ビジネスルール

| 用語 | 意味・制約 |
| :---- | :---- |
| プロジェクト | shikiban が扱う 1 つのフォルダー。正規化済みのローカル絶対パス（`\\?\` を付けない形）で識別する。エージェントの作業ディレクトリとツリーはこの内側に限る |
| 登録済みプロジェクト | `state.json` の `projects` にあるもの。「New」「reifu を導入」「フォルダーを追加」で登録され、「一覧から外す」で登録だけ消える |
| ワークスペースフォルダー | 設定の `workspace_dirs`。直下（1 階層だけ）で `.reifu.jsonc` を持つフォルダーと、bare 構成の `<hub>`（直下に `.reifu.jsonc` がなく `.bare` フォルダーを持つ）の `<hub>/*`・`<hub>/worktrees/*` のうち `.git` ファイルと `.reifu.jsonc` の両方を持つフォルダーを一覧に自動で出す（リンク・ジャンクションは辿らない）。表示名は bare 配下なら `<hub 名> / <フォルダー名>`。「フォルダーを追加」で `<hub>` を選ぶと `main` → `master` → 最初に見つかったワークツリーを登録する（仕様 022）。New の作る場所の候補にもなる |
| エージェント定義（`AgentDef`） | 対話を始められる AI エージェント 1 種類。`id`・表示名・コマンド配列・最初の指示の渡し方（`prompt_args`）。内蔵は `claude` / `codex` / `antigravity` / `gemini`。Gemini の既定は無効 |
| 最初の指示（`prompt`） | 対話の開始時にエージェントへ渡す固定の文字列。設定の `[prompts]` にある `phase0` / `add_feature` / `investigate`、または衝突解消用の固定指示 `resolve_merge` のいずれか。プロンプトファイルの中身ではなく「このファイルを読んで従って」などの短い指示 |
| エディター定義（`EditorDef`） | 「エディターで開く」の対象 1 種類。`id`・表示名・コマンド配列（最後にプロジェクトのパスを足して起動）。内蔵は `zed` / `vscode` / `goland` |
| 起動先（`Launcher`） | エージェントを動かす場所。`windows_terminal`（新規タブ）と、その代わりの `console`（新しいコンソールウィンドウ） |
| 段階（`Stage`） | プロジェクトの進み具合。§4.2 の規則で `status` と Git の状態から決める |
| reifu 操作 | shikiban が子プロセスとして呼ぶ reifu のサブコマンド。`preset list` / `new` / `init` / `status` / `phase list` / `ps` / `logs` / `sync` / `link` / `run` |
| ラン | `reifu run --stream-json` の 1 回分。1 つのプロジェクトにつき同時に 1 つまで |
| AI チャット（`ChatAgent`） | 右の列でプロジェクトごとに AI と対話する機能。対象は `claude` / `antigravity`（`codex` はダミーで実行不可、`chat_unavailable`）。会話は「プロジェクト × AI」ごとにメモリ上で保持し、ファイルやログには保存しない。権限は「相談だけ」（既定）と「編集も許可」の 2 種（仕様 022 §3.6） |
| セットアップ項目（`SetupItemId`） | 初回起動時のセットアップで確認・導入する固定 11 項目（必須: Git・Git の名前とメール・reifu・内蔵エージェント 4 種から 1 つ以上、任意: Rust・Go・Node.js・Windows Terminal） |
| セットアップ確認結果（`SetupCheckReport`） | 各項目の状態（`ok` / `missing` / `installing` / `queued` / `failed` / `unavailable`）・検出パス・理由と、必須項目の不足有無（`has_missing_required`）と有効なエージェントの検出有無（`has_enabled_agent`）をまとめた判定結果。再確認で裏のインストーラーを検出した場合は `background_installer_notice` に案内を載せる |

ビジネスルール:

* 選んでいるプロジェクトを切り替えても、実行中のランは止めない。ランの表示はラン自身のプロジェクトに紐づけて残し、一覧にも「実行中」の印を出す。
* `.reifu.jsonc` のないプロジェクトでは、「reifu を導入」「エディターで開く」「エージェントを起動」「ツリー」だけを有効にする。
* reifu の実行ファイルが見つからなければ、reifu を使う操作をすべて無効にして案内を出す。Git が見つからなければ、Git を使う操作（`git init`・設計のコミット）を無効にする。
* 起動時にバックグラウンドで必須のセットアップ項目を確認し、1 つでも欠けていればセットアップ画面を自動で開く。閉じると次の起動まで自動では開かない（閉じたことは保存しない）。必須が欠けている間はプロジェクト画面の上に案内バナー（「セットアップが終わっていません」と「開く」ボタン）を出す。
* セットアップはアプリのメモリに持つ待ち行列から 1 件ずつ導入する。単体の「入れる」と、まとめての対象（Git・reifu の表順）は末尾に追加する。待機中の「取り消す」はその項目を外す。「中止」は実行中の 1 件に中止を通知し、待ち行列を空にする。失敗や時間切れのあとも次の項目へ進む。開始直前に裏のインストーラーを検出した項目は、元の状態のまま行に案内を添えて次へ進む。導入後はレジストリから `PATH` を取り直して再確認し、実行ファイルの一括検出もやり直す。
* `SetupStateEvent` は確認結果、実行中の ID、待機中の ID、項目ごとの開始時刻（Unix エポックからのミリ秒）と最後のログ、直近 500 行、完了・失敗の有無を保持する。再確認で得た結果には、実行中と待機中の状態を重ねる。ダイアログを開き直すと `setup_get_status` から復元する。アプリ終了で消える。
* セットアップ画面の「ターミナルで起動」はプロジェクト内作業ディレクトリ制約の唯一の例外とし、作業ディレクトリを `%USERPROFILE%` に固定して最初の指示なしで起動する（UI からパスや引数は受け取らない）。
* New・導入のプレビューでは、選んだプリセットに必要な任意ツール（`rust-cli`→Rust、`go-cli`→Go、`ts-web` / `ts-electron`→Node.js）が不足していれば警告と「セットアップを開く」ボタンを出す（作成自体は止めない）。表にないプリセット（`minimal` や独自プリセット）では警告を出さない。

## 2. エンティティ・永続化設計（ファイル / データベース）

### 2.1 設定ファイル `%APPDATA%\shikiban\config.toml`

ユーザーが手で編集できる TOML。ファイルがなければ内蔵の既定値で動き、設定画面で保存するか「設定ファイルを開く」を選ぶと作る。保存は一時ファイルに書いてからの置き換え（アトミック）で行う。起動時の読み込みに失敗した場合は既定値で動く。再読み込みの失敗時は現在の設定を使い続ける。どちらもエラーを表示し、ファイルを修正して再読み込みするまで保存を拒否する。最後に読み込んでからファイルが外部で変更されていた場合も、上書きせずに再読み込みを求める。

```toml
version = 1

[general]
reifu_path = ""                  # 空なら reifu.exe を自動検出する
git_path = ""                    # 空なら git.exe を自動検出する
launcher = "windows_terminal"    # windows_terminal | console
workspace_dirs = []              # 例: ['C:\Users\me\projects']。直下と bare 構成の <hub> 配下を見る
show_details = false             # 詳細を表示する（プロモード、仕様 019）。オフならファイルツリーを出さない

[tree]
hidden = [".git", "node_modules", "target", ".reifu"]   # 名前の完全一致で隠す

[prompts]
phase0 = "Read prompts/phase0.md and follow the instructions in it."
add_feature = "Read prompts/add_feature.md and follow the instructions in it."

[[agents]]
id = "claude"
name = "Claude"
command = ["claude"]
prompt_args = ["{prompt}"]       # 空配列なら最初の指示を渡せない（Phase 0 などのボタンは無効）
enabled = true

[[agents]]
id = "codex"
name = "Codex"
command = ["codex"]
prompt_args = ["{prompt}"]
enabled = true

[[agents]]
id = "antigravity"
name = "Antigravity"
command = ["agy"]
prompt_args = ["-i", "{prompt}"]  # agy 1.5.18 の --prompt-interactive
enabled = true

[[agents]]
id = "gemini"
name = "Gemini"
command = ["gemini"]
prompt_args = ["-i", "{prompt}"]
enabled = false

[[editors]]
id = "zed"
name = "Zed"
command = ["zed"]
enabled = true

[[editors]]
id = "vscode"
name = "VS Code"
command = ["code"]
enabled = true

[[editors]]
id = "goland"
name = "GoLand"
command = ["goland"]             # PATH と既知のインストール先から探す
enabled = true
```

* ユーザーの `[[agents]]` / `[[editors]]` は、同じ `id` の内蔵定義を丸ごと置き換える。内蔵にない `id` は追加になる。内蔵を消すには `enabled = false` にする。並び順は内蔵 → 追加の順。
* 既定の最初の指示が ASCII だけなのは、`.cmd` 経由で起動するエージェント（npm でインストールした CLI など）でも文字化けや危険文字の問題が起きないようにするため。対話の言語は各プロジェクトの `AGENTS.md` とエージェント側の設定に従う。
* エージェントの起動時の引数は `command` → `prompt_args`（`{prompt}` を最初の指示に置き換えたもの）の順。最初の指示なしで起動するときは `command` だけ。

実行ファイルの設定が空、またはエージェント・エディターのコマンドがファイル名の場合は、PATH のあとに仕様 003 §3.2 の既知の場所を探す。設定で絶対パスを指定した場合はそのパスだけを確認する。検出結果は設定画面で参照でき、config.toml には保存しない。

### 2.2 状態ファイル `%APPDATA%\shikiban\state.json`

アプリが自動で書く。壊れていたら無視して空の状態で始め、次に保存するときに作り直す（警告を表示する）。

```json
{
  "version": 1,
  "projects": [
    { "path": "C:\\Users\\me\\projects\\my-app", "added_at": "2026-11-28T07:00:00Z", "last_opened_at": "2026-11-28T08:00:00Z" }
  ],
  "selected": "C:\\Users\\me\\projects\\my-app",
  "new_defaults": { "parent": "C:\\Users\\me\\projects", "preset": "rust-cli", "agent": "claude" },
  "run_defaults": { "implementer": "claude", "reviewer": "codex", "no_review": true, "notify": true },
  "skipped_reifu_update": null,
  "skipped_shikiban_update": null
}
```

* `projects` は `path` を一意キーとし、最大 500 件まで。読み込み時に実在しないパスは一覧で「見つからない」と表示する（自動では消さない）。
* 読み込み時にバージョン不一致・500 件超過・重複キー・ローカル絶対パス以外（UNC 等）が含まれる場合は壊れた状態として扱い、警告を出して空の状態で起動する（起動時に UNC へのネットワークアクセスを発生させない）。
* 一覧の並びは `last_opened_at` の新しい順。ワークスペースフォルダーから見つけた未登録のものはその後ろに名前順で出し、選ぶと登録する。
* 「New」の適用後は親フォルダーとプリセットを記憶する。「reifu を導入」の適用後はプリセットだけを更新する。reifu が成功し Git の初期化に失敗したときも、登録・選択と既定値の保存を行う。エージェントの既定値は選択を変更した時点で保存する。
* New に前回の親フォルダーがなければ、`workspace_dirs` の先頭を使う。両方なければ場所を選ぶまで確認を無効にする。チェックを入れた場合は、作成・Git 初期化・状態の登録が成功したあとで正規化済みの親を `workspace_dirs` の末尾に保存する。重複と上限（20 件）を保存時にも確認する。設定保存のエラーは `workspace_error` で返し、登録済みプロジェクトを保持する。

* `skipped_reifu_update` と `skipped_shikiban_update` は、それぞれ見送った版を `v` なしで保存する。省略時は未指定。reifu の必須更新には適用しない。
* `run_defaults` はランのプロセス起動後に実装担当・レビュー担当・レビューなし・通知を更新する。同じ担当でレビューする場合は両方に同じ名前を記録し、レビューなしならレビュー担当を空にする。`RunDefaults::default()` と開始ダイアログの既定は「レビューなし」（`no_review: true`）とし、開始ダイアログは前回の選択や保存済みの `run_defaults.no_review` にかかわらず毎回「レビューなし」を開いた状態にする（仕様 022）。レビューするランには `--review --reviewer <名前>`、しないランには `--no-review` を渡し、`--resume` のときはどちらも渡さない（reifu が前回の設定を引き継ぐ）。`--resume` の既定値は最新ランから毎回判断し、`--skip-completed` は reifu 0.20 で廃止されたため使わない（完了済みを飛ばすのは reifu の既定）。`--allow-dirty` は毎回オフで確認を求める。

### 2.3 reifu の出力（読み取る型）

reifu リポジトリの `docs/design/02_data_modeling.md`（「コンパニオン API のレスポンス」「`RunEvent` の NDJSON スキーマ」）と `HOWTO.md`（「コンパニオンから CLI を呼び出す」）を正本とする。shikiban は以下だけを型として持ち、未知のフィールドは無視し、未知の `type` は `Other` として読み取り、進捗の更新には使わない。

* `preset list --json`: `{ name, source }` の配列
* `new <dir> [--dry-run] --json` / `init <dir> [--dry-run] --json`: `SetupReport`（`command`, `root`, `preset`, `dry_run`, `files[]`, `links[]`, `changed_paths[]`, `warnings[]`）
* `status <dir> --json`: `root`, `state_missing`, `has_issues`, `links[]`, `targets{}`, `runner{ blocked, git_repo, git_dirty, phases[], pending_phases?[], agents[{ name, available, is_custom, executable? }], latest_run?{ run_id, started_at, updated_at, status, completed, total } }`。`pending_phases` は最新チェックポイントで完了していない現在のフェーズの名前を昇順で返す。空配列は未完了フェーズなし、省略は旧版 reifu で不明を表す。
* `phase list <dir> --json`: フェーズの名前と状態（`completed` / `pending` 等）。`get_project_overview` で完了数・全体数・一覧を作る（仕様 022 §3.3）。
* `ps --json`: 実行中の reifu プロセス一覧（`command` / `dir` / `options` / `progress` / `started_at` / `elapsed_ms` / `canceling`）。`list_running` で登録済み・ワークスペースのパスに一致するものだけ返す（仕様 022 §3.3）。
* `logs <dir> --json`: ランの記録（`agent` / `reviewer` / フェーズ状態・失敗情報）。古い記録の `implementer` / `implement_agent` は alias で読む（仕様 022 §3.1・§3.3）。
* `sync <dir> [--dry-run] --json`: `SyncReport`（`dry_run`, `changed_paths[]`, `warnings[]`, `targets{}`）
* `link <dir> [--check | --force] --json`: `LinkCommandReport`（`has_issues`, `links[]`）。`--check` の Exit 3 は「問題あり」として正常に読む
* `worktree add --json --from <ref> <name>`: `WorktreeAddReport`（`path`, `branch?`, `linked`, `synced`）。リンク段階で終了コード 1 を返すことがあるため、作成結果の `path` が同じグループの仲間と確認できた場合は作成を成功扱いし、`linked: false` かつ新しいワークツリーがクリーンなときに限り `link --force` と `sync` をやり直す（仕様 023 §3.6）
* `worktree remove --json --delete-branch [--dry-run] <name>`: `WorktreeRemoveReport`（`path`, `branch?`, `dry_run`, `branch_deleted`）。先に `--dry-run` で `path` と `branch` が対象と一致することを確かめてから本実行する。`--force` は付けない（仕様 023 §3.8）
* `run <dir> ... --stream-json`: `schema_version: 1` の `RunEvent`。`schema_version` が 1 以外なら読むのをやめ、ランを「非対応の形式」として中止する

### 2.4 Git の出力（読み取る型）

* `git status --porcelain=v1 -z --untracked-files=all`: コミット対象の一覧（状態の 2 文字とパス）。設計のコミットの確認画面と `get_project_overview` の `worktree.dirty` で使う。
* `git rev-parse --verify HEAD`: コミットが 1 つでもあるか（段階の判定で使う）。
* `git rev-list --left-right --count refs/heads/<base_branch>...HEAD`: 基準でないワークツリーにおける基準ブランチとの差（`behind` / `ahead`）。`get_project_overview` の `worktree` フィールドに載せる（仕様 023 §3.5）。失敗しても概要全体は失敗にせず `worktree` を `null` にする。
* `git show-ref --verify --quiet refs/heads/<branch>`: 機能追加ワークツリー作成時のローカルブランチ重複チェック（`GitOp::ShowRefBranch`、仕様 023 §3.6）。
* `git log -z --max-count=50 --format=%s refs/heads/<base_branch>..<head>`: マージ確認ダイアログで表示するコミット件名一覧（最大 50 件、仕様 023 §3.7）。
* `git merge-tree --write-tree --name-only --no-messages -z refs/heads/<base_branch> <head>`: 作業ツリーを変えない衝突ファイル検出（仕様 023 §3.7）。
* `git merge-base --is-ancestor HEAD <head>` / `git merge --ff-only <head>` / `git merge --no-ff --no-edit -m "Merge branch '<branch>'" <head>` / `git merge --abort`: 検査済みコミットハッシュ（40 または 64 桁の 16 進）を使ったマージと失敗時（`MERGE_HEAD` あり）の復帰（仕様 023 §3.7）。
* `git status --porcelain=v1 -z --ignored`: ワークツリー削除確認で表示する無視ファイル・フォルダー一覧（`!!`、最大 50 件、`.env` で始まるものを先頭に寄せ中身は読まない、仕様 023 §3.8）。

### 2.5 ワークツリーグループ（仕様 023 §3.1〜§3.3）

* `ProjectListItem` に `group_key`（正規化した共通ディレクトリー。非 git なら `null`）、`group_name`（bare 構成は `<hub 名>`、通常リポジトリは元のフォルダー名）、`branch`（切り離された HEAD 等は `null`）、`is_base`（`main` → `master` → 非 bare の元のフォルダー → パス順）を追加する。
* 仲間ワークツリーは git を起動せず `<共通>/worktrees/*/gitdir` と各 `HEAD`（1 ファイル 64 KiB・1 グループ 100 件まで、リンク/ジャンクション不可・相互参照一致・`.reifu.jsonc` あり）から検出し、一覧と `known_project_paths` に含める。
* グループの仲間が 1 つでも登録済みなら、別メンバーを選んでも `state.projects` を増やさず `selected` だけを変える。「一覧から外す」はグループ全体の登録を外す（ファイルは消さない）。登録がなくワークスペースだけから見つかったグループには出さない。登録済み・選択中のワークツリーが消えて `<hub>`（`.bare`）が残っている場合は、起動時と一覧取得時に既定ワークツリーへ付け替える。
* 左の列は、仲間が 2 つ以上のグループを親（`group_name`・プリセット・`実行中 n` / `停止 n` / `作業中のブランチ n` のまとめ）と子（ブランチ名、なければフォルダー名。基準を先頭にし `基準` バッジ、続けて実行中 → 停止 → その他 → 名前順）のツリーで出し、1 つだけまたは非 git の項目は単一行で出す。見出しは `実行中 n / プロジェクト m`（`m` はグループと単一行の数）。開閉状態はアプリを閉じるまでメモリにだけ保持し、畳んだグループに選択中の子がある場合は親を選択中の見た目にする。
* 概要（`get_project_overview`）の `worktree` があるとき、段階が `done`・`dirty` でない・`ahead > 0` なら `マージ待ち`、`done` で `ahead = 0` なら `基準と差なし` とし、`behind > 0` なら進みの行に `基準より n 件遅れ` を足す。
* グループの中で `last_commit_at`（HEAD のコミット日時）が最も新しい行に `最新` を付ける（基準が同じ日時で並ぶときは基準だけ。未コミットの変更は数えない）。フェーズの一覧は、最後に完了したものより前の完了分を既定で折りたたむ
* `preview_worktree_merge(project)` は `{head, branch, base_branch, base_path, commits, ahead, behind, conflicts}` を返す。`merge_worktree(project, expected_head)` は対象・基準の両方を `ProjectBusyTracker::try_acquire_pair` で押さえて条件を再検査し、早送り可能なら `--ff-only`、そうでなければ `--no-ff` で取り込み、失敗時に `MERGE_HEAD` があれば `--abort` する。
* `resolve_merge` は `PromptKind::ResolveMerge` で固定指示を渡し、ブランチ名は検査（英数字と `._/-` のみ、先頭は英数字、200 文字まで）を通ったものだけを含める。
* `preview_worktree_removal(project)` は `{path, branch, ignored, ignored_total}` を返す。`remove_worktree(project)` は基準でない・`ahead == 0`・`dirty` でない・実行中ラン/チャットがないことを確認し、`reifu worktree remove --json --delete-branch --dry-run` の `path` / `branch` 一致確認後に削除を実行する。成功後は登録の付け替え・基準ワークツリー選択・画面とバックエンドのチャット会話消去を行う。

## 3. バリデーション・セキュリティ制約

* **許可される入力形式**:
  * `id`（エージェント / エディター）: `^[a-z0-9][a-z0-9_-]{0,31}$`。同じ種類の中で重複は不可。
  * `name`: 1〜40 文字、制御文字なし。
  * `command[]`: 1 個以上。各要素は 1〜512 文字で制御文字（`\0`, `\r`, `\n` など）を含まない。先頭は実行ファイル名か絶対パス。
  * `prompt_args[]`: 0 個以上。各要素は `command[]` と同じ制約で、`{prompt}` を 1 回まで含めてよい（それ以外の `{...}` は不可）。
  * `[prompts]` の各値: 1〜1000 文字、制御文字なし。
  * `reifu_path` / `git_path`: 空、または実在する `.exe` の絶対パス（正規化後もローカル絶対パスかつ `.exe` であること）。`workspace_dirs[]`: 実在するローカルディレクトリの絶対パス（最大 20 個）。
  * 新しいプロジェクトの名前: `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`、末尾が `.` でない、Windows の予約名（`CON` / `PRN` / `AUX` / `NUL` / `COM1`〜`COM9` / `LPT1`〜`LPT9`、拡張子付きを含む）でない。親フォルダーは実在し、`親\名前` はまだ存在しない。
  * 機能追加ワークツリーの名前（仕様 023 §3.6）: `validate_worktree_name` で `^[a-z0-9][a-z0-9_-]{0,49}$`、`main` / `master` / `worktrees` および Windows の予約名でないことを検査し、フォルダー名とブランチ名に使う。
  * プリセット: `preset list` が返した名前のどれか。
  * コミットメッセージ: 1〜2000 文字、`\0` を含まない（改行は可）。
  * Git の名前・メールアドレス（セットアップ画面）: 前後の空白を除いて 1〜200 文字、改行・`\0` を含まない。メールアドレスは `@` を 1 つだけ含み、その前後が空でない。
  * セットアップ導入・ログイン起動の IPC: 導入は `SetupItemId` の列挙値のみ、ログイン起動は内蔵エージェント ID のみを受け取り、winget のパッケージ ID・パス・任意の引数は UI から渡せない。
  * AI チャット（仕様 022 §3.6）: `agent` は `codex` / `claude` / `antigravity` の列挙のみ（`codex` は `chat_unavailable` で拒否）。本文は空白だけ不可・最大 20,000 文字で、コマンドライン引数には一切含めず標準入力だけで渡す（書いたら閉じる）。会話 ID は AI の出力から取得し `^[0-9A-Za-z-]{1,64}$` に合うものだけを使う。1 回の応答の上限は 30 分。同じ「プロジェクト × AI」の同時送信と、そのプロジェクトでラン等（`list_running` を含む）が実行中の「編集も許可」送信は `busy` で拒否する。
* **拒否する入力**:
  * **パス**: 相対パス、UNC（`\\` で始まる、`\\?\UNC\` を含む）、実在しない、ディレクトリでない、正規化後にプロジェクトの外になるもの（`..`・シンボリックリンク・ジャンクションでの脱出）。ツリーもこの検査を通ったものだけ展開する（脱出するリンクは表示するが開けない）。
  * **コマンドインジェクション**: シェルは使わない。`command[0]` を絶対パス、`PATH`（`PATHEXT`）、既知の場所の順で解決し、`.exe` は直接起動する。`.cmd` / `.bat` に解決された場合だけ `cmd.exe /d /c` で包み、そのときは残りの引数（最初の指示・パスを含む）に `& | < > ^ % ! " ( )` と改行が含まれていれば拒否する（BatBadBut 対策）。
  * **Windows Terminal の引数**: `wt.exe` はコマンドライン中の `;` を区切りとして解釈するので、`wt.exe` に渡す要素に含まれる `;` は `\;` にエスケープする。
  * **自由入力**: 画面で入力された文字列のうちコマンドラインに入るのは、プロジェクト名（上の規則で検査済み）とコミットメッセージ（`git.exe` に配列で直接渡す。シェルも `cmd.exe` も通さない）だけ。
  * **境界外値**: 上限を超える設定値は読み込みエラーにする（黙って丸めない）。
* **デフォルト値・NULL / 空値の扱い**: 設定ファイルにないキーは既定値。`[[agents]]` / `[[editors]]` が空配列なら内蔵定義だけを使う。有効なエージェントが 0 個なら「設定でエージェントを有効にしてください」と出す。

## 4. 状態遷移・処理フロー

### 4.1 新規作成・導入

`SetupRequest` は `kind`、`parent`・`name`（New）または `dir`（導入）、`preset`、`allow_nested_repo` を受け取る。`allow_nested_repo` は入れ子のリポジトリを作ることへの確認を表す真偽値で、省略時は `false`。`SetupPreview` は dry-run の `report: SetupReport`、最も近い親リポジトリの絶対パス `parent_repo`（該当なしは `null`）、および選んだプリセットに足りない任意ツール `missing_tools: MissingPresetTool[]` を返す。

| 状態 | 条件 | 期待される挙動 |
| :---- | :---- | :---- |
| `input` | 「New」または「reifu を導入」を押した | 親フォルダー・名前（New のみ）・プリセットを入力する。入力の検査に通るまで「確認」は無効 |
| `preview` | 「確認」を押した | `reifu new\|init <dir> --preset <p> --dry-run --json` の `files` / `changed_paths` / `warnings` を表示する。親リポジトリがあれば警告を表示し、チェックが入るまで「作成」「導入」を無効にする |
| `applying` | 「作成」または「導入」を押した | 親リポジトリを再検査する。確認が不足していれば最新のプレビューに戻る。適用できる場合は reifu の実行後、直下に `.git` がなければ `git init`。途中のボタンは無効 |
| `done` | すべて成功した | プロジェクトを登録して選び、段階 `design_pending` を表示する |
| `error` | どこかで失敗した | 失敗した手順とエラーを表示する。reifu が成功して `git init` が失敗した場合もプロジェクトは登録し、`git init` をやり直すボタンを出す |

### 4.2 段階の判定（`Stage`）

上から順に最初に当てはまるものにする。入力は `status --json`・Git の状態・アプリで実行中のランの有無。段階の欄はバッジ・説明・ボタンだけを出し、「次: <ボタン名>」は出さない（仕様 019）。

| 段階 | 条件 | 次にやること（表示とボタン） |
| :---- | :---- | :---- |
| `not_reifu` | `.reifu.jsonc` がない | 「reifu を導入」 |
| `no_git` | `runner.git_repo = false` | 「Git を初期化」 |
| `running` | このアプリでランを実行中 | ボタンなし。進み具合と「中止」はランの欄に出す（仕様 019） |
| `blocked` | `runner.blocked = true`、または（`runner.phases` が空または `pending_phases` が空でない・不明であり）`latest_run.status` が `blocked` / `failed` | 「`BLOCKED_REPORT.md` またはログを確認して、run を再開（`--resume`）」 |
| `design_pending` | `runner.phases` が空 | 「Phase 0 開始」 |
| `uncommitted` | `runner.git_dirty = true` | 「設計をコミット」（フェーズ以外の変更があっても同じボタン。一覧で確認できる） |
| `ready` | 上のどの行にも該当せず、未完了フェーズが不明または空でなく、最新ランが全完了していないか、`runner.pending_phases` が空でない | 「run 開始」。最新ランが全完了で未完了フェーズがあれば「新しいフェーズ: 05_x_clipboard」のように名前を表示する |
| `done` | （`runner.phases` が空でなく `runner.pending_phases` が空の配列かつ `runner.blocked = false`）または（最新ランが全完了し、`runner.pending_phases` が空または不明） | 「機能追加を始める」 |

最新ランの全完了は `latest_run.status = completed`、`latest_run.total > 0`、`latest_run.completed = latest_run.total` のすべてを満たす状態とする。reifu 0.20 では `runner.phases` が空でなく `pending_phases` が空配列かつ `runner.blocked = false` なら、最新ランが失敗でも完了の台帳を正として未コミットの変更がなければ `done` とする（`pending_phases` がないときは従来どおり）。開始ダイアログでは最新ランの状態が `completed` 以外（または完了数が総数未満）なら `--resume` を既定で選ぶ。これに「フェーズを選んで始める」（`--from <phase>`、「このフェーズだけ」なら `--phase <phase>`。どちらも `--force` を付けて完了済みでもやり直す。既定のフェーズは未完了の最初）を加えた二つの選択肢は排他とし、どちらも選ばなくてもよい。開いたときはフェーズを選ぶ方は外しておく（仕様 020・022）。`--skip-completed` は reifu 0.20 で廃止されたため使わない。

* `RunSummary.status`（= `PhaseStatus`）が取りうる値は `pending` / `implementing` / `implemented` / `reviewing` / `completed` / `failed` / `blocked`（`docs/reference/reifu_cli.md` §4 で確認済み）。未知の値が将来追加された場合は `other` として安全に読み、完了扱いにはしない。
* 段階は、プロジェクトを選んだとき・更新ボタン・各操作の後・アプリのウィンドウが前面に戻ったときに取り直す。

### 4.3 reifu 操作・Git 操作

| 状態 | 条件 | 期待される挙動 |
| :---- | :---- | :---- |
| `idle` | 操作していない | ボタン有効 |
| `busy(op)` | 単発の操作（reifu の `status` 以外 / Git）を実行中 | 同じプロジェクトへの他の操作ボタンを無効にする。タイムアウトは 60 秒（`new` / `init`）、30 秒（その他） |
| `confirm(op)` | `sync --dry-run` / `link --check` / コミット対象の一覧の結果を表示中 | ユーザーの「適用」「修復」「コミット」を待つ。キャンセルで `idle` |
| `running` | ランを実行中 | 進み具合を表示し、「中止」を出す。`status` は実行できる。`sync` / `link` / コミット / 新しいランは無効 |
| `finished(status)` | ランの終端イベント（`run_completed` / `run_failed` / `run_plan`）を受けた、またはプロセスが終了した | 結果を表示し、`status` を取り直す |

* `status` は他の操作と並行して実行してよい（読み取りのみ）。
* ランの中止は reifu の stdin パイプを閉じて行う（`--cancel-on-stdin-eof`）。10 秒たっても終わらなければプロセスを強制終了する。
* 実行中のランがある状態でウィンドウを閉じようとしたら確認ダイアログを出す。「ランを中止して終了」で全ランの stdin を閉じ、最長 10 秒待つ。期限に達したら残っている reifu プロセスを強制終了する。
* ランの表示状態は NDJSON から作る。reifu 0.20 の `RunState` / `RunPlan` / `PhaseRunRecord` の `agent` キーを読み、古いラン記録の `implementer` / `implement_agent` は serde の alias で互換読み込みする（UI に渡すフィールド名は `implementer` のまま、仕様 022）。最後のハートビートの時刻と、該当するイベントの経過時間を記録する。ログは改行で分けて末尾 500 行を保持する。`step_started` と、`log` の出どころ（フェーズ・ステップ・担当）が変わったときに `── <phase> / <step> / <agent> ──`（担当がなければ `── <phase> / <step> ──`）の見出しを 1 行挟む（仕様 018）。開始時の `state` の `agent`（旧 `implementer`）・`reviewer`・`no_review` も持ち、UI は今のフェーズの流れ（実装 → レビュー → 次のフェーズか「完了」）を矢印の図で出す（仕様 019）。`--resume` で `step_started` が省かれる場合は、コミットなどに付いたステップと開始時の担当から補う。

## 5. エラー方針・終了コード

### 5.1 プロセスの終了コード

| コード | 種別 | 発生条件 |
| :---- | :---- | :---- |
| `0` | 正常終了 | ウィンドウを閉じた。多重起動で既存のインスタンスを前面に出して終わった場合 |
| `1` | 起動失敗 | WebView2 がないなど、続行できない初期化の失敗 |

### 5.2 UI に返すエラー（Tauri コマンドの `Err`）

`{ "code": "<コード>", "message": "<日本語の説明>" }` の形で返し、トースト表示やダイアログに使う。

| コード | 発生条件 |
| :---- | :---- |
| `config_invalid` | 設定ファイルの構文・バリデーションエラー（行番号やキー名を含める） |
| `path_invalid` | 相対パス・UNC・不存在・ディレクトリでない |
| `path_outside_root` | 正規化後にプロジェクトの外 |
| `name_invalid` | 新しいプロジェクトの名前が規則に合わない |
| `project_exists` | 作成先がすでに存在する |
| `project_limit_reached` | 登録済みプロジェクト数が上限（500 件）に達している |
| `prompt_unsupported` | 最初の指示の渡し方（`prompt_args`）がないエージェントで対話を始めようとした |
| `command_not_found` | エージェント・エディター・`wt.exe` の実行ファイルが見つからない（名前・探した場所・設定で絶対パスを指定できることを表示） |
| `unsafe_argument` | `.cmd` / `.bat` 経由で危険な文字を含む引数 |
| `launch_failed` | プロセスの起動に失敗した |
| `reifu_not_found` / `git_not_found` | reifu / Git の実行ファイルが見つからない（探した場所と絶対パスの指定方法を案内） |
| `reifu_failed` / `git_failed` | 想定外の終了コードで終わった（stderr の末尾 20 行を含める） |
| `reifu_bad_output` | JSON として読めない・`schema_version` が非対応 |
| `busy` | 同じプロジェクトで別の操作またはランが実行中 |
| `nested_repo_unconfirmed` | `<親のパス>` の Git リポジトリの中です。入れ子のリポジトリを作ることを確認してください |
| `timeout` | 単発の操作またはセットアップの導入・ダウンロードが上限時間を超えた |
| `storage_failed` | 設定・状態ファイルの保存やアプリ状態のロック取得に失敗した |
| `setup_failed` | セットアップの導入コマンド・reifu のダウンロードや検証・レジストリ更新に失敗した |
| `cancelled` | ユーザーがセットアップの導入を中止した |
| `chat_unavailable` | 未対応の AI チャット（`codex` のダミー）へ送信しようとした |

reifu の終了コード `2`（ドリフト・衝突・ランの安全停止）は「エラー」ではなく結果として表示する。`link --check` の `3` も同様に扱う。

## ネットワーク確認と調査のデータ（仕様 009）

* プロジェクト一覧の `preset` は `.reifu.jsonc` の `project.preset` から取得する。最大 64 文字で、読み取れなければ省略する。
* ネットワーク確認の対象プリセットは `go-cli`・`go-library`・`go-wails`・`kotlin-android`・`python-uv`・`rust-cli`・`rust-rune`・`rust-tauri`・`ts-web`・`ts-electron`（仕様 009・022）。
* `status --json` の `sandbox` は任意。フィールド全体がない場合はネットワーク無効として扱わない。「このまま始める」の選択は正規化済みプロジェクトパスをキーにアプリのメモリに保持する。
* `[prompts].investigate` は設定ファイルの任意キーで、Phase 0 と同じ長さ・文字種の検証を行う。対象フェーズ名は reifu の最新ラン記録から取得する。
* `secret_scan_failed` はラン ID とフェーズ名で相関付ける。アプリを起動し直したときは reifu がフェーズ記録に保存した検出エラーを使う。スキャン結果の IPC は、範囲とコミット数、検出項目のパス・行・コミット・ルール・伏せた値・重さを返す。

## PATH・バージョン・Codex の信頼のデータ（仕様 010）

* `SetupCheckReport` に `reifu_version`（`reifu version --json` の `version`。読めなければ `null`）と `reifu_update_required`（最低バージョン `0.21.0` より古い）を足す。サイドバーと設定画面のバージョンはこの値から出す。shikiban のバージョンは Tauri のアプリ情報から取る。
* `status --json` の `codex` は任意。`codex.trust`（`trusted`・`untrusted`・`unknown`）がないとき（古い reifu・Codex を使わない）は信頼の確認をしない。
* `reifu_run_start` は、Codex を使うランで `codex.trust` が `unknown` なら `confirm_codex_trust` を返す。UI は聞いたあと `trust_prompt_handled: true`（013 で `codex_prompt_handled` から改名）を付けて呼び直す。「今はしない」は正規化済みプロジェクトパスをキーにアプリのメモリに保持する。`untrusted` は `codex-trust-warning` イベントで知らせて続ける。
* 調査の `codex_trust`（ネットワークの文字列があり、`network_access` が `true` で、最新のランが Codex を使い、`codex.trust` が `trusted` でない）は、`RunRecovery.trust_codex: true` で再開する。再開では `reifu codex trust` を呼び、未コミットの変更を許してから報告書を消す。

## 作ったプログラムのコマンド（仕様 016）

* `project_commands(project)` は `.reifu.jsonc`（JSONC）の `workflow.commands` から `step` が `Start`・`Run`・`Package` のもの（同じ step は最初の 1 つ）をこの順で `{step: "start" | "run" | "package", label, command, ready, reason}` で返す。`.reifu.jsonc` がない・読めない・プロジェクトの外を指すときは空。
* `label` は `Start` が「起動」、`Run` が「開発者モードで起動」（`Start` がないときは「起動」）、`Package` が「インストーラーを作る」。
* `ready` が偽になるのは、`workflow.require_files` のどれかがない（絶対パス・`..` を含むものもないとみなす）か、`command` が英数字と `. _ : / = @ + -` の語を空白で区切ったもの（32 語・200 文字まで）でないとき。
* `run_project_command(project, step)` は step だけを受け取り、`.reifu.jsonc` を読み直して、最初の語を `PATH` / `PATHEXT` で解決し、`cmd.exe /d /k <解決したパス> <残りの語>` をプロジェクトで設定の `launcher` で起動する。返す `LaunchResult.name` は `command`。
* `project_installer(project)` は、`Package` コマンドがあるプロジェクトの出力先（`.reifu.jsonc` の `workflow.package_output` → `package.json` の `build.directories.output` → 既定 `release`・`dist`）直下の通常ファイルから最新の `.exe` / `.msi` を探し、`{name, modified_ms}` を返す（仕様 021）。絶対パス・`..`・リンクやジャンクションでのプロジェクト外脱出・サブディレクトリは除外する。
* `open_project_installer_folder(project)` は UI からファイルパスを受け取らず、`project` だけから最新のインストーラーを再検出して Windows の `SHOpenFolderAndSelectItems` でエクスプローラー上に選択表示し、ファイル名を返す。

## 作ったアプリのアイコン（仕様 017）

* `project_icon(project)` は、`.reifu.jsonc` の `project.preset` が `ts-electron` のときだけ `{icon: {data_url, width, height} | null, problem: string | null}` を返す（ほかは `null`）。`icon` も `problem` もなければ `build/icon.png` がない。
* `replace_app_icon(project, path)` は、PNG の印と IHDR・正方形・256〜4096（大きさは IHDR で先に確かめ、通ったものだけを最後まで読む）・10 MB までを確かめ、`build`（リンク・ジャンクションでプロジェクトの外を指すものは拒否）の一時ファイルに書いてから `build/icon.png` に置き換える。合わないときは `path_invalid` で、何も書かない。
* 表示は `data:image/png;base64,…` で、CSP は `default-src 'self'; img-src 'self' data:`。

## Phase 0 の資料（仕様 015）

* `add_phase0_references(project, paths)` は、選択中のプロジェクトの `docs/references/` にファイルをコピーし、相対パス（`docs/references/要件.pdf`）の一覧を返す。20 個まで・1 つ 50 MB まで。ファイルでないもの・相対パス・上限を超えるもの・`docs` か `docs/references` がリンク（ジャンクション）でプロジェクトの外を指すものは、何もコピーせずに断る（`path_invalid` / `path_outside_root`）。同じ名前は上書きせず `名前 (2).拡張子`。コピーの途中で失敗したら、その呼び出しでコピーしたものを消して `storage_failed`。
* Phase 0 の起動のとき、`docs/references/` にファイルがあれば、`prompts.phase0` の最後に決まった文 ` The user put reference files in docs/references/. Read them before asking questions.` を足す。ファイル名は引数に入れない。

## プリセットの切り替えのデータ（仕様 011）

* `NewDefaults.preset_chosen` は、`preset` を 011 から保存したか。ない（偽の）ときは、011 より前に既定のまま保存された値として使わず、「Phase 0 で決める」（`minimal`）を選ぶ。New・「reifu を導入」の完了のたびに `true` で保存する。
* New・「reifu を導入」の選択肢は `minimal` を「Phase 0 で決める（おすすめ）」として一番上に置き、組み込みのプリセットだけに説明（`ts-electron — TypeScript の Windows アプリ（Electron）`）を付ける。
* `status --json` の `recommended_preset` は任意（古い reifu・記録がないときは出ない）。`preset_recommendation(project)` は、それが `minimal` でなく、`.reifu.jsonc` の `project.preset` と違い、`reifu preset list` にあるときだけ `{current, recommended}` を返す（ほかは `null`）。
* `preset_apply(project, preset)` は一覧にあることを確かめてから `reifu preset apply <preset> <dir> --json` を呼び、`{report: {preset, previous, changed, files, skipped, synced, backup_path}, missing_tools}` を返す。Exit 2（書き換えのあとの sync が止まった）でも結果を返し、UI が `synced: false` を知らせる。Exit 1 は `ReifuFailed`（何も書かれていない）。

## 全エージェントの信頼のデータ（仕様 013）

* `status --json` の `trust` は任意（古い reifu では出ない）。キーは reifu のエージェントの名前、値は `trusted`・`untrusted`・`unknown`・`not_required`（知らない値は `unknown`）。`trust` があれば Codex も `trust.codex` で判定し、`codex` は使わない。
* `reifu_run_start` は、再開でないランの担当（レビューなしなら実装担当だけ）のうち `unknown` のものを `{"confirm_trust":{"agents":[…]}}` で返す。`untrusted` は `codex-trust-warning` で知らせる。`trust` がなければ 010 の `confirm_codex_trust` のまま。
* `reifu_agent_trust_status(project)` は `trust` を返す（ないときは `null`）。`reifu_trust_agents(project, agents)` は `reifu trust <dir> --agent a,b --json` を呼び、`agents[]`（`agent`・`trust`・`changed`・`config_path`・`backup_path`・`error`）を返す。`reifu trust` の Exit 1（失敗したエージェントがある）でも JSON を読み、`error` のあるエージェントを `<agent>: <理由>` でまとめて `ReifuFailed` にする（成功したものは登録済みのまま）。名前は組み込みの 4 つだけで、ほかは reifu を呼ばずに断る。
* 「今はしない」は、正規化済みプロジェクトパスとエージェントの名前の組をキーにアプリのメモリに保持する。
* 調査の `agent_trust`（`recovery`・`agents: ["claude"]`）: 止まったフェーズのログか報告書に `this workspace has not been trusted`（大文字小文字を区別しない）があり、ランの担当に `claude` がいて、`trust.claude` が `trusted` でないとき。秘密情報の次、ネットワークより先に判定する。`RunRecovery.trust_agents` で再開し、`reifu trust --agent …` で登録して、未コミットの変更を許してから報告書を消す。ネットワークの設定は変えない。

## 利用の上限のデータ（仕様 012）

* `status --json` の `agent_limits` は任意（古い reifu・上限中のエージェントがないときは出ない）。キーは reifu のエージェントの名前（`claude`・`codex`・`gemini`・`agy`）で、値は `detected_at`・`until`（RFC 3339。ないときは復帰する時刻が不明）・`message`。shikiban の設定のエージェントは reifu の名前に直して照らし合わせる（`antigravity` とコマンドが `agy` のものは `agy`）。
* フェーズの記録の `failure_kind` が `review_failed`（レビュー担当が完了にしない・判定なし）・`implement_incomplete`（実装担当が終わらなかったと報告）なら、調査の `agent_report`（`phase`・`kind`・`error`）を返す（reifu 022、仕様 018）。ダイアログは `error` と、「再開」でレビュー（または実装）からやり直すことを出す。
* フェーズの記録（`logs --json`）の `failure_kind: "usage_limit"` と `limit_agent`・`limit_until` から、調査の `usage_limit`（`phase`・`agent`・`until`）を返す。ネットワーク・秘密情報・Codex の信頼より先に判定する。
* `reifu_clear_limit(agent)` は `reifu limits clear <agent> --json` を呼ぶ。プロジェクトは渡さない。組み込みの 4 つ以外の名前は reifu を呼ばずに断る。

## 制限時間とゲートのデータ（仕様 014）

* `RunOptions.timeout_minutes` は `null` か 60・90・120。値があるときだけ `reifu run` に `--timeout <N>m` を渡し、ほかの値は `UnsafeArgument` で断る。覚える既定（`RunDefaults`）には入れない。
* `RunRecovery.timeout_minutes` は時間切れから再開するときだけ UI が付ける。付いているときはネットワークの設定も Codex の信頼も変えず、`--resume --allow-dirty --timeout <N>m` で始める。
* フェーズの記録の `failure_kind: "timeout"` と `timeout`（`30m0s`）から調査の `timeout`（`recovery`・`timeout`）を、`failure_kind: "gate_failed"` と `gate_command`・`gate_attempts` から調査の `gate_failed`（`phase`・`command`・`attempts`）を返す。利用の上限の次、秘密情報・ネットワークより先に判定する。
* `status --json` の `gate` は任意（古い reifu では出ない）: `gate`（`gate_steps`・`gate_retries`・`gate_timeout`）・`approved`・`approved_at`・`is_approved`。`is_approved` が偽なら `reifu_run_start` が `ReifuFailed` で断る。
* ランのイベントの `gate_command`・`attempt`（1 始まり）を進み具合の `gate_command`・`gate_attempt` に持つ。手順が変わったら消す。`implement_gate`・`review_gate` ではエージェントの名前を出さない。

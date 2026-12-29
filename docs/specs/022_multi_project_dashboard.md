# 022_multi_project_dashboard — reifu 0.20 対応・複数プロジェクトの進捗・AI チャット

## 1. 背景・目的

* reifu 0.20 では `run --skip-completed` がなくなり、JSON の担当のキーが `implementer` / `implement_agent` から `agent` に変わった。今の shikiban はランを始められず、始まっても `run_started` を読めない（2026-12-29 に実物で確認）。
* bare 構成（`<hub>/.bare` + `<hub>/main` など）のプロジェクトは `<hub>` 直下に `.reifu.jsonc` がないので、ワークスペースの一覧に出ない。
* 選んだプロジェクトの状態しか見えず、ほかのプロジェクトがどのステップを、どの AI で進めているかわからない。ターミナルで始めたランは shikiban に出ない。

画面を 3 つの列にする。左は全プロジェクトの一覧と状態、中央は選んだプロジェクトの進捗と仕様、右は AI チャット（Codex / Claude / Antigravity）。

## 2. スコープ

### In-Scope
* reifu 0.20 の引数・JSON への対応と、必要な最低バージョンの引き上げ
* bare 構成のワークツリーの検出と表示名
* 全プロジェクトの段階・フェーズの進み・ステップ・担当 AI の表示（ターミナルで始めたランを含む）
* 中央の列での進捗と仕様書の表示（読み取り専用）
* 右の列の AI チャット

### Out-of-Scope
* ターミナルで始めたランの中止、`reifu feature` / `worktree` の GUI 化
* 仕様書の編集、全文検索
* Codex のチャットの実行（タブだけのダミーにする。§3.6）
* チャットの履歴のファイル保存（アプリを閉じると画面の履歴は消える）、画像の添付、モデルの選択、Gemini のチャット

## 3. 詳細仕様

### 3.1 reifu 0.20 への対応

* 必要な reifu の最低バージョンを `0.20.0` にする。古いときは既存の「必須の reifu 更新」の案内を出す。
* `args_run` は `--skip-completed` を付けない。完了済みを飛ばすのは reifu の既定。`RunOptions.skip_completed` は IPC・UI からもなくす。担当は `--agent` で渡す。
* 「フェーズを選んで始める」（仕様 020。完了済みでもやり直す）では、`--from` / `--phase` に `--force` を付ける。`--force` はほかの場合には付けない（`--resume` と併用できない）。
* 開始ダイアログの「完了済みのフェーズを飛ばす」をなくす。
* **レビューは「レビューなし」を既定にする**（2026-12-29 に決定）: 開始ダイアログは、前回の選択や保存済みの `run_defaults.no_review` にかかわらず、開くたびに「レビューなし」（`--no-review`）を選んだ状態にする。レビューするランでは、その都度レビュー担当を選ぶ。`RunDefaults::default()` と UI の初期値も `no_review: true` にする。前回のランの再開では、そのランの設定に従う。
* `RunState` / `RunPlan` の `agent`、`PhaseRunRecord` の `agent` を読む。古いランの記録も読めるよう、`implementer` / `implement_agent` を serde の alias で受ける。UI に渡す名前は今のままでよい。
* `run_started` より前に `run_failed` だけが届く場合、知らないイベント・知らないフィールドがある場合も、ランの表示を壊さない。
* プリセット名の表示に、`go-library`・`go-wails`・`kotlin-android`・`python-uv`・`rust-rune`・`rust-tauri` を足す。知らないプリセットはそのままの名前を出す。
* 仕様 009 のネットワークの確認の対象に、`go-library`・`go-wails`・`kotlin-android`・`python-uv`・`rust-rune`・`rust-tauri` を足す。
* 段階の判定: `runner.phases` が空でなく、`pending_phases` が空の配列で、`runner.blocked` が `false` なら、最新ランが失敗でも `blocked` にしない（完了の台帳を正とし、未コミットの変更がなければ `done`）。`pending_phases` がないときの判定は今のまま。
* `fake-reifu` の出力を 0.20 の形に直し、廃止されたフラグを受けたらエラーにする（本物とのずれをテストで見つけるため）。

### 3.2 bare 構成のプロジェクトの検出

* `workspace_dirs` 直下のフォルダーに `.reifu.jsonc` がなく、`.bare` フォルダーがあれば `<hub>` とみなす。`<hub>/*` と `<hub>/worktrees/*` のうち、`.git` ファイルと `.reifu.jsonc` の両方を持つフォルダーを、それぞれ 1 つのプロジェクトとして一覧に出す。これより深くは探さない。
* リンク・ジャンクションは辿らない。正規化したパスがワークスペースの内側にあることを確かめる（今の検査と同じ）。
* 表示名: 親または祖父（親が `worktrees` のとき）に `.bare` フォルダーがあるプロジェクトは `<hub 名> / <フォルダー名>` とする。登録済みのプロジェクトにも同じ規則を使う。
* 「フォルダーを追加」で `<hub>` を選んだときは、`<hub>` の `main`（なければ `master`、なければ最初に見つかったワークツリー）を登録する。ワークツリーがなければ今の規則に従う。

### 3.3 全プロジェクトの状態

IPC を 2 つ足す。どちらも、一覧（登録済み＋ワークスペース）にあるパスだけを受け付け、ほかは `path_invalid` にする。

1. `get_project_overview(project)`: `reifu status --json` と `reifu phase list --json` から、段階（`Stage`）・表示名・完了数・全体数・フェーズの一覧（名前と `completed` / `pending`）を返す。
2. `list_running()`: `reifu ps --json` を 1 回呼び、一覧のプロジェクトに一致するもの（正規化したパスで比べる）だけを返す。項目は `project` / `command` / `progress` / `started_at` / `elapsed_ms` / `canceling` / `phase` / `phase_index` / `phase_total` / `step` / `agent`。
   * `command` が `run` のものは `reifu logs <dir> --json` も読み、実行中のフェーズの状態と担当を取る。`implementing` は実装担当（フェーズの `agent`、なければランの `agent`）、`reviewing` は `reviewer`。
   * `progress` は `2/5 02_cache (implement)` の形なら分解する。合わなければ文字列のまま見せる。`_gate` で終わるステップは reifu 自身の検査なので、担当は空にする。
   * `run` 以外（`feature` / `spec review` / `lessons extract`）は、担当を `options` の `--agent=` から取り、なければ空にする。
   * `logs` が読めなくても、その項目を落とさず、わかる範囲で返す。

UI の取り直し:
* `list_running` は、ウィンドウが見えている間だけ 3 秒ごと。前の呼び出しが終わるまで次を呼ばない。失敗しても一覧を消さず、前の値を残す。
* `get_project_overview` は、起動時・一覧が変わったとき・そのプロジェクトのランが終わったとき・ウィンドウが前面に戻ったとき（前回から 30 秒以上）に呼ぶ。同時に 4 つまで。1 つの失敗でほかを止めない。
* shikiban で始めたランは、今の `reifu-run-event` の進み具合を優先する。同じランを二重に出さない。

### 3.4 左の列（プロジェクト一覧）

各行に、名前・プリセット・状態のバッジ・進みを出す。

| 状態 | 表示 |
| :---- | :---- |
| 実行中 | `実行中`、`フェーズ 2/5 02_cache`、`実装 · Codex` のように、ステップと担当 AI、経過時間 |
| 実行中（ゲート） | ステップを `検査` とし、担当は出さない |
| 仕様の作成中（`feature` / `spec review`） | `仕様作成中` / `仕様レビュー中` と担当。`waiting_input` なら `回答待ち` |
| それ以外 | 段階の表示名（設計前・未コミット・実装待ち・停止・完了など）と `完了数/全体数` |
| 取得中・失敗 | `確認中` / `状態を取得できません`（理由は `title`） |

* 担当の表示名は `claude` → Claude、`codex` → Codex、`agy` / `antigravity` → Antigravity、`gemini` → Gemini。ほかはそのまま。
* 並びは、実行中・回答待ち → 停止 → そのほか（今の並び）。色だけで区別せず、必ず文字を出す。
* 見出しに `実行中 2 / 全 12` の件数を出す。
* 状態の更新で一覧を描き直しても、スクロール位置とキーボードのフォーカスを保つ。

### 3.5 中央の列（進捗と仕様）

* 見出し・段階・操作の下に「進捗」と「仕様」のタブを置く。既定は「進捗」。
* 「進捗」: 完了数の棒、フェーズの一覧（完了・実行中・未着手・失敗。実行中の行にはステップと担当 AI）、今のランの欄。ターミナルで始めたランも、`list_running` の内容で同じ形に出す（`ターミナルで実行中` と書き、中止ボタンは出さない）。reifu パネルなど今ある欄はこのタブに残す。
* 「仕様」: `docs/specs/*.md` と `docs/design/*.md` の一覧と本文。既定で開くのは、実行中または次のフェーズのファイルに書かれた最初の `docs/specs/<名前>.md`、なければ番号が最大の仕様書。チェック項目があれば `済み 3/8` を出す。
* IPC: `list_project_docs()` は選択中のプロジェクトの文書の相対パス・題（最初の見出し）・チェック項目の数と、既定で開く文書を返す。`read_project_doc(path)` は本文を返す。
  * 受け付けるのは `docs/specs/` と `docs/design/` 直下の `.md` だけ。リンク・ジャンクション、正規化後にプロジェクトの外になるもの、1 MiB を超えるものは断る。UTF-8 でない部分は置換文字にする。
* Markdown の表示: `marked` の字句解析の結果から DOM を組み立て、文字は必ず `textContent` で入れる（`innerHTML` を使わない）。見出し・段落・リスト・チェック項目・表・コード・引用・強調に対応する。生の HTML は文字として出す。リンクは文字だけを出し、画像は代替の文字を出す。CSP は変えない。

### 3.6 右の列（AI チャット）

* `Codex` / `Claude` / `Antigravity` のタブ、会話、入力欄、「送信」「停止」「新しい会話」を置く。Enter で送信、Shift+Enter で改行。変換の確定の Enter（`isComposing`）では送らない。
* **Codex はダミー**（2026-12-29 に決定）: タブは出すが、選ぶと「Codex のチャットは準備中です」と出し、入力欄・送信・権限の切り替えを無効にする。プロセスは起動しない。IPC も `codex` を `chat_unavailable` で断る。ランの担当としての Codex と、ターミナルでの起動には影響しない。
* 会話は「プロジェクト × AI」ごとに分ける。プロジェクトを切り替えても会話と実行は続き、戻ると見える。
* 権限は「相談だけ」（既定）と「編集も許可」の 2 つ。会話ごとに選び、アプリの起動のたびに「相談だけ」に戻る。「編集も許可」のときは、AI がファイルを変更できることを入力欄の上に常に出す。
* そのプロジェクトでランなど（`list_running` を含む）が動いている間は、「編集も許可」では送れない（理由を出す）。「相談だけ」では送れる。
* IPC: `chat_send(project, agent, message, allow_edit)` / `chat_cancel(project, agent)` / `chat_reset(project, agent)`。イベント `chat-event`（`project` / `agent` / `turn` / `kind`: `delta` | `tool` | `notice` | `done` | `error` | `canceled` / `text`）。
* `agent` は `codex` / `claude` / `antigravity` の列挙だけ。実行ファイルは設定の `AgentDef.command` から今の解決方法で決める。引数は次の定数だけを使う（設定の `command` に余分な引数があれば先頭に残す）。

| AI | 引数（相談だけ / 編集も許可） | 続きの会話 | 標準入力 |
| :---- | :---- | :---- | :---- |
| Claude | `-p --output-format stream-json --verbose --include-partial-messages` に、`--tools Read,Glob,Grep --strict-mcp-config`（MCP のツールもなくす）/ `--permission-mode acceptEdits` | `--resume <id>` | 本文 |
| Codex | なし（ダミー） | なし | なし |
| Antigravity | `--mode` に `plan` / `accept-edits`、`--input-format stream-json --output-format stream-json`。最後に `-p=` | `--conversation <id>`（`-p=` の前） | `{"event":"user","message":{"role":"user","content":"<本文>"}}` と改行 |

* 本文は必ず標準入力で渡し、コマンドラインに入れない。書いたら標準入力を閉じる。上限は 20,000 文字、空白だけは断る。
* 会話の ID は AI の出力から取り、`^[0-9A-Za-z-]{1,64}$` に合うものだけを使う。
* 出力（1 行 1 JSON）の読み方（2026-12-29 に Claude Code 2.1.358・agy 1.6.4 の実物で確認）:
  * Claude: ID は `system` / `init` の `session_id`。本文は `stream_event` の `event.delta.text`（`text_delta`）。`assistant` の全文は、差分を 1 つも受けていないときだけ使う（二重に出さない）。ツールは `assistant` の `tool_use` の `name`。終わりは `result`（`is_error` なら `error`）。
  * Antigravity: ID は `init` の `conversation_id`。中身は `event` と同じ名前のキーの下に入る。本文は `step_update.step_type = agent_response` の `step_update.text_delta`。ほかの `step_type`（`user_input` / `system_message` を除く）は `tool`（名前は `tool_name`、なければ `step_type`。同じ `step_index` は 1 回だけ）。終わりは `result`（`result.status` が `SUCCESS` でなければ `error`）。
  * 知らない行・JSON でない行は無視する。終わりのイベントなしで終了したら、終了コードと stderr の末尾 20 行を `error` にする。
* 同じ「プロジェクト × AI」で同時に送れるのは 1 つ。終わりのイベントは、プロセスが終わって次を送れるようになってから出す。起動の準備中の「停止」「新しい会話」では、プロセスを起動しない。送れなかった本文は入力欄に戻す。「停止」はプロセスツリーごと止める。アプリの終了時にも動いているチャットをすべて止める（ランがなければ確認は出さない）。
* 1 回の応答は 30 分まで。画面に残す会話は 1 つあたり 200 件、1 件 200,000 文字まで。
* 見つからない・ログインしていない・つながらないときは、AI の出した理由をそのまま見せる。shikiban は別のモデルや設定に切り替えない。
* 応答は §3.5 と同じ Markdown の表示を使う。
* 会話の中身をログやファイルに書かない（各 AI の CLI が自分の履歴に残すことは README に書く）。

### 3.7 レイアウト

* 左 300px・中央（残り）・右 380px。それぞれ別にスクロールする。ウィンドウの初期の幅は 1440。
* 右の列は見出しのボタンで畳める。幅が 1200px 未満では既定で畳み、開くと中央の上に重ねる。

## 4. 受け入れ基準

### 4.1 reifu 0.20（Phase 28）
- [x] 始める・再開・フェーズを選んで始める、のそれぞれで 0.20 が受け付ける引数になる。`--skip-completed` をどこからも出さない
- [x] 開始ダイアログの既定が「レビューなし」で、前回レビューありで始めたあとや、保存済みの `no_review: false` があっても変わらない
- [x] 0.20 の `run_started` / `run_plan` / `logs --json` と、古い記録の両方を読める
- [x] 全フェーズ完了のあとに失敗したランが残っていても、`停止` ではなく `完了` になる
- [x] 0.20 より古い reifu で、必須の更新の案内が出る
- [x] bare 構成のワークツリーが `<hub> / <名前>` で一覧に出る。リンク経由・`.git` のないフォルダーは出ない。`<hub>` を追加すると `main` が登録される

### 4.2 全プロジェクトの状態（Phase 29）
- [x] 各行に状態・フェーズの進み・ステップ・担当 AI が文字で出る
- [x] ターミナルで始めた `reifu run` が、フェーズ・ステップ・担当つきで出て、終わると消えて段階が取り直される
- [x] 1 つのプロジェクトの失敗でほかの表示が止まらない。同時に動く `status` は 4 つまで
- [x] 一覧にないパスを IPC が断る

### 4.3 進捗と仕様（Phase 30）
- [x] 「進捗」にフェーズの一覧と、実行中の行のステップ・担当 AI が出る
- [x] 「仕様」に仕様書と設計書が出て、既定で今のフェーズの仕様書が開く
- [x] 本文の生の HTML・スクリプトが実行されず、文字として出る
- [x] `docs/specs`・`docs/design` の外、リンク、大きすぎるファイルを断る

### 4.4 チャットの実行（Phase 31）
- [x] Claude と Antigravity の引数が §3.6 の表のとおりで、本文がコマンドラインに入らない
- [x] 実物から写した出力の見本を読み、本文・ツール・知らせ・終わり・エラーになる
- [x] 2 回目の送信で同じ会話が続く。「新しい会話」で切れる
- [x] 「停止」とアプリの終了で子プロセスが残らない
- [x] `codex` への送信を Rust 側で断り、プロセスを起動しない
- [x] ランが動いている間、「編集も許可」を Rust 側で断る

### 4.5 チャットの画面と仕上げ（Phase 32）
- [x] Codex のタブは「準備中」と出て、入力と送信ができない
- [x] 3 列で表示され、AI のタブ・送信・停止・新しい会話・権限の切り替えが動く
- [x] プロジェクトを切り替えても会話が混ざらず、戻ると続きが見える
- [x] 起動のたびに「相談だけ」に戻り、「編集も許可」のときは警告が出たままになる
- [x] README・設計書・手動確認の手順が新しい画面と reifu 0.20 に合っている

# reifu CLI 仕様の抜粋（shikiban 用の参照コピー）

> 出典: 兄弟リポジトリ `reifu`（コミット `a502e1f`、2026-11-29）の `docs/design/02_data_modeling.md` §6・§7・「コンパニオン API のレスポンス」・「`RunEvent` の NDJSON スキーマ」、`HOWTO.md` §7、`internal/model`。
>
> エージェントはプロジェクト外（`../reifu`）を読めない（Antigravity のヘッドレス実行では自動拒否されてランが止まる）ため、必要な部分をここに写している。reifu が更新されたら人が取り直す。エージェントはこのファイルを編集しない。

## 1. 終了コード

| コード | 意味 |
| :---- | :---- |
| `0` | 正常終了 |
| `1` | 引数エラー、`.reifu.jsonc` の構文・バリデーション違反、I/O エラー、ホームディレクトリ保護、対象ディレクトリ不存在 |
| `2` | `sync` の外部変更（`DRIFTED` / `CONFLICT`）・`--import` の危険コマンド、`status --quiet` の異常、`hook verify` の失敗、`run` の安全停止（エージェント異常終了・タイムアウト・中断・`BLOCKED_REPORT.md`） |
| `3` | `link --check` のリンク整合性エラー（`CLAUDE.md` / `GEMINI.md` が `AGENTS.md` と別の実体） |

## 2. コンパニオンから CLI を呼び出す（HOWTO §7）

1. `reifu preset list --json` でプリセットを選ぶ。`reifu new <dir> --dry-run --json` または `reifu init <dir> --dry-run --json` で予定を表示し、適用時に `--dry-run` を外す。
2. `reifu status <dir> --json` で設定とランナーの状態を読む。`reifu sync <dir> --dry-run --json` は変更予定と警告を返し、`reifu sync <dir> --json` で適用する。
3. `reifu link <dir> --check --json` は Exit 3 でも結果を取得できる。リンクを作成・修復するには `reifu link <dir> --json` を使う（`--force` で強制再構築）。
4. `reifu run <dir> --implementer codex --reviewer claude --stream-json --cancel-on-stdin-eof` を stdin パイプ付きで起動する。イベントは stdout から 1 行ずつ JSON として読み、stderr も並行して読む。中断するには親側の stdin 書き込みパイプを閉じ、終端イベントと終了コードを受け取る。`--dry-run --stream-json` では `run_plan` が 1 行返る。

5. 機能追加でフェーズを足した後は、`status --json` の `runner.pending_phases` を見る。Git 管理の台帳 `prompts/phases/completed.json`（時刻 `at`）と、`.reifu.run.json`・`.reifu/runs/<run_id>/run.json` の全ラン履歴（同一 `run_id` はチェックポイント優先、`started_at` 降順・同値は `run_id` 降順で各フェーズを含む最も新しいラン）のうち新しい方で判定し（同時刻は台帳優先）、未完了の名前が昇順で並ぶ。読めない・壊れた `run.json` や破損した台帳は警告を出さずに飛ばし、全完了なら `[]`、台帳も読めるラン記録もなければ `runner.phases` と同じになる。残りを実行するには手順 4 のコマンドに `--skip-completed` を付ける。引き継いだフェーズは開始・終端イベントの `state.phases` に含まれる（台帳のみで完了済みになったフェーズはコミット・ログパスが空）。フェーズ単位のイベントは実際に実行する分だけ届く。各フェーズの決め手（`ledger` / `run` / `none`）や `orphans` の一覧には `reifu phase list <dir> --json`、手動での完了・未完了切替には `reifu phase mark / unmark <name>... --dir <dir> --json` を使う。

ランの最終結果だけ必要なら `run --json`、保存済みのサマリ一覧には `logs --list --json` を使う。

主なフラグ:

| サブコマンド | フラグ |
| :---- | :---- |
| `new <dir>` / `init [dir]` | `--name` / `--preset <name>` / `--spec <file>` / `--strict` / `--no-docs` / `--no-settings` / `--no-hooks` / `--link-mode <mode>` / `--agents <csv>` / `--dry-run`（`init` は `--force` も） |
| `link [dir]` | `--mode <mode>` / `--check` / `--force` |
| `sync [dir]` | `--import` / `--force` / `--create` / `--no-hooks` / `--dry-run` |
| `status [dir]` | `--quiet` / `--json` |
| `run [dir]` | `--implementer <agent>` / `--reviewer <agent>` / `--phase <name>` / `--from <name>` / `--no-review` / `--no-commit` / `--allow-dirty` / `--resume` / `--skip-completed` / `--timeout <dur>` / `--notify[=mode]` / `--on-finish <command>` / `--dry-run` / `--json` / `--stream-json` / `--cancel-on-stdin-eof` |

`--skip-completed` と `--phase`・`--from`・`--resume` はそれぞれ排他（併用は Exit 1）。

### 2.1 `run --skip-completed`

新しいランを作り、`.reifu.run.json` と `.reifu/runs/<run_id>/run.json` の全ラン履歴から、各フェーズを含む最も新しいランの記録を名前（大文字小文字を区別しない）で探し、それが完了済みならその `status`、`implement_commit`、`review_commit`、`implement_log`、`review_report`、`commands_log`、`duration_ms` を引き継ぐ。新規・未完了・失敗・停止のフェーズは先頭ステップから実行する。

* 完了済みかどうかは、Git に入る台帳 `prompts/phases/completed.json`（時刻 `at`）と全ラン履歴のうち新しい方で決める（同時刻は台帳）。台帳だけで完了済みのフェーズは `completed` として写り、コミットとログのパスは空になる。
* フェーズが完了すると、ランは台帳に書き、そのフェーズの最後のコミットに含める。台帳がなければ、初めて書くときにランの記録から取り込む。
* 履歴は同一 `run_id` ならチェックポイントを優先し、`started_at` の新しい順（同値は `run_id` 降順）にたどる。フェーズを含まないラン（`--from` / `--phase` で一部だけ実行したもの）は飛ばし、どのランにも含まれないフェーズは未完了とする。
* 読めない・壊れた `run.json` は stderr に 1 行ずつ警告を出して飛ばす。読める記録が 1 つもなければ警告を出し、全フェーズを対象とする。
* 未完了のフェーズがなければ、エージェントを起動せずに新しい完了状態を保存して Exit 0 を返す。
* dry-run では計画に完了済みフェーズを含め、保存を行わない。全フェーズ完了時の `--dry-run --json` では `implementer` が名前の空なオブジェクトになることがある。
* 引き継いだ記録のログ・レビューのパスは元のランのディレクトリを指したまま。
* フェーズ本文の編集を反映して再実行するには `--phase <name>` を使う。

### 2.2 `reifu phase`

* `reifu phase list [dir] [--json]`: 各フェーズの `status`（`completed` / `pending`）・`decided_by`（`ledger` / `run` / `none`）・`at`・`run_id`。台帳にあって今のファイルがない名前は `orphans`。
* `reifu phase mark|unmark <name>... [--dir <dir>] [--no-commit] [--dry-run] [--json]`: 台帳に `completed` / `pending` を手で書き、既定では台帳のファイルだけを `chore(phase): mark completed|pending <name>, ...` でコミットする。知らない名前やランの実行中は Exit 1。

### 2.3 `run --on-finish`

* ランが終わったとき（完了・失敗・停止・中止・タイムアウト・実行するフェーズなし）に 1 回だけコマンドを実行する。指定は `--on-finish <command>` → 環境変数 `REIFU_ON_FINISH` の順。`--on-finish=""` で打ち消す。`.reifu.jsonc` には書けない。
* 実行は、ランの状態の保存と `--stream-json` の終端イベント（`run_completed` / `run_failed`）・`--json` の結果の書き出しのあと。コンパニオンが終端イベントを受け取るのは遅れない。
* コマンドはシェルを通さず空白で分ける（`"` で囲む・`\"`）。作業ディレクトリはプロジェクトのルート。上限 60 秒。出力は reifu の標準エラーに流れ、標準出力には混ざらない。失敗しても reifu の終了コードは変わらない。
* 環境変数 `REIFU_RUN_ID` / `REIFU_RUN_STATUS`（`completed` / `failed` / `blocked`）/ `REIFU_ROOT` / `REIFU_COMPLETED` / `REIFU_TOTAL` / `REIFU_EXIT_CODE` と、標準入力の JSON（`schema_version: 1`・`event: "run_finished"`・`run_id`・`root`・`status`・`exit_code`・`error`・`started_at`・`finished_at`・`completed`・`total`・`phases[]`）を渡す。
* エージェントの子プロセスには `REIFU_ON_FINISH` を渡さない。

エージェント名（`--implementer` / `--reviewer`）の規則: `^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`。内蔵は `claude` / `codex` / `gemini` / `agy`（別名 `antigravity`）。

## 3. コンパニオン API のレスポンス

操作系コマンドの `--json` は単一 JSON 値を返す。以下の必須配列は項目がなければ `[]` になる。

| 型 | JSON フィールド |
| --- | --- |
| プリセット一覧 | `name` と `source` を持つオブジェクトの配列 |
| `SyncReport` | `root`, `dry_run`, `state_missing`, `changed_paths`（パス配列）, `warnings`（文字列配列）, `targets`（エージェント名 → `TargetReport`）, `skills`（`LinkReport` 配列） |
| `LinkCommandReport` | `root`, `mode`, `check`, `has_issues`, `links`, `skills`。検査結果に問題があれば JSON 出力後に Exit 3 |
| `SetupReport` | `command`（`new` / `init`）, `root`, `preset`, `dry_run`, `files`（雛形ファイルのパス配列）, `links`, `changed_paths`, `warnings`。dry-run の `links` は予定の宛先と現在の状態を示す |
| `RunnerStatus` | `blocked`, `git_repo`, `git_dirty`, `phases`（拡張子なしの昇順の名前配列）, `pending_phases`（必須配列。`phases` のうち、全ラン履歴でそのフェーズを含む最も新しいランが `completed` でない名前。昇順。読める記録が 1 つもなければ `phases` と同じ）, `agents`（名前昇順の `AgentStatus` 配列）, `latest_run`（取得できた場合の `RunSummary`。なければ省略） |
| `AgentStatus` | `name`, `available`, `is_custom`, `executable`（検出した場合の絶対パス。なければ省略） |
| `RunSummary` | `run_id`, `started_at`, `updated_at`, `status`, `completed`, `total` |
| `LinkReport` | `target`, `status`, `mode`（任意） |
| `TargetReport` | `path`, `status` |

`status --json` は既存のレポートに `runner` を追加する。ランナーの状態は `has_issues` と `status --quiet` の終了判定から独立している。設定ファイルが未作成のディレクトリでも `status --json` は `runner` と `state_missing: true` を返す。

### 3.1 `reifu status --json` の例

```json
{
  "root": "/abs/path/to/project",
  "env": "windows",
  "state_missing": false,
  "has_issues": false,
  "links": [{ "target": "CLAUDE.md", "status": "OK", "mode": "hard" }],
  "skills": [{ "target": ".claude/skills/my-skill", "status": "OK", "mode": "junction" }],
  "targets": {
    "claude": { "path": ".claude/settings.json", "status": "IN_SYNC" },
    "codex": { "path": ".codex/config.toml", "status": "IN_SYNC" },
    "gemini": { "path": ".gemini/settings.json", "status": "SKIPPED" }
  },
  "runner": {
    "blocked": false,
    "git_repo": true,
    "git_dirty": false,
    "phases": ["01_foundation", "02_launch_and_tree"],
    "pending_phases": [],
    "agents": [{ "name": "claude", "available": true, "is_custom": false, "executable": "C:\\path\\to\\claude.exe" }],
    "latest_run": {
      "run_id": "20261128T084719Z-2b1934b00ac63c8b",
      "started_at": "2026-11-28T08:47:19Z",
      "updated_at": "2026-11-28T09:31:20Z",
      "status": "failed",
      "completed": 2,
      "total": 5
    }
  }
}
```

（`skills` は `status` では空なら省略される。`runner` の例は `internal/model` の型から組み立てたもの。）

## 4. 列挙値（`internal/model` で確認）

* `TargetReport.status`: `STATE_MISSING` / `IN_SYNC` / `MASTER_UPDATED` / `DRIFTED` / `CONFLICT` / `SKIPPED`
* `LinkReport.status`: `OK` / `MISSING` / `DIFFERENT` / `BROKEN` / `COPY`
* `LinkReport.mode`・`LinkCommandReport.mode`: `auto` / `hard` / `symlink` / `copy` / `junction`
* `RunSummary.status`（= フェーズの状態 `PhaseStatus`）: `pending` / `implementing` / `implemented` / `reviewing` / `completed` / `failed` / `blocked`
  * 求め方: 全フェーズが `completed` なら `completed`。それ以外は、先頭から見て最初の `completed` でないフェーズの状態（例: 2 件完了・3 件目が `failed` → `failed`、途中で中断されたら `implementing` などが残る）。フェーズが 0 件なら `pending`。
  * `completed` は `completed` 状態のフェーズ数、`total` はフェーズ総数。

## 5. `RunEvent` の NDJSON スキーマ

`run --stream-json` は各行を UTF-8 / LF の JSON オブジェクトとして出力する。常に `schema_version: 1`、`type`、`timestamp`（UTC RFC3339Nano）、`elapsed_ms` を含む。`elapsed_ms` が意味を持つのは `heartbeat`、`step_completed`、`phase_completed`、`phase_failed` で、他のイベントでは `0` になる。以下の追加フィールドは空なら省略する。

| `type` | 主な追加フィールド |
| --- | --- |
| `run_plan` | `plan` |
| `run_started` | `run_id`, `state` |
| `phase_started` | `phase`, `phase_index`（1 始まり）, `phase_total`, `step` |
| `step_started` | フェーズ識別情報, `step`, `agent`, `path`, `warning`（カスタムエージェント） |
| `log` | フェーズ識別情報, `step`, `agent`, `text` |
| `heartbeat` | フェーズ識別情報, `step`, `agent` |
| `commit` | フェーズ識別情報, `step`, `commit` |
| `step_completed` | フェーズ識別情報, `step`, `agent`, `commit`, `path` |
| `phase_completed` | フェーズ識別情報, `status: "completed"` |
| `phase_failed` | フェーズ識別情報, `status: "failed" \| "blocked"`, `error`, `denied_commands`（許可不足で拒否されたコマンドがある場合） |
| `run_completed` | `run_id`, `status: "completed"`, `state` |
| `run_failed` | `run_id`, `status: "failed" \| "blocked"`, `error`, `denied_commands`, `state` |

`--skip-completed` で引き継いだフェーズは `run_started` と終端イベントの `state` に含まれる。フェーズ単位のイベントは実行したフェーズからだけ送られ、完了数と総数には引き継いだフェーズも含まれる。

ランごとの終端イベントは `run_plan`、`run_completed`、`run_failed` のうち 1 行。ランナーが終端を送る前にエラー終了した場合は、CLI が `run_failed` を補う。フォールバックの `status` は `BLOCKED_REPORT.md` による Exit 2 で `blocked`、それ以外で `failed` になる。`--resume` で `implement_commit` / `review_commit` から再開したステップでは `commit` / `step_completed` が出て、`step_started` は省略される。キャンセルとタイムアウトはどちらも `failed` になり、`error` の `context canceled` / `context deadline exceeded` で区別できる。

`RunEvent` の Go の型（フィールド名と JSON 名）:

```go
type RunEvent struct {
	SchemaVersion  int          `json:"schema_version"`
	Type           RunEventType `json:"type"`
	Timestamp      time.Time    `json:"timestamp"`
	RunID          string       `json:"run_id,omitempty"`
	Phase          string       `json:"phase,omitempty"`
	PhaseIndex     int          `json:"phase_index,omitempty"`
	PhaseTotal     int          `json:"phase_total,omitempty"`
	Step           string       `json:"step,omitempty"`
	Agent          string       `json:"agent,omitempty"`
	Commit         string       `json:"commit,omitempty"`
	Path           string       `json:"path,omitempty"`
	Text           string       `json:"text,omitempty"`
	ElapsedMS      int64        `json:"elapsed_ms"`
	Status         PhaseStatus  `json:"status,omitempty"`
	Error          string       `json:"error,omitempty"`
	Warning        string       `json:"warning,omitempty"`
	DeniedCommands []string     `json:"denied_commands,omitempty"`
	Plan           *RunPlan     `json:"plan,omitempty"`
	State          *RunState    `json:"state,omitempty"`
}

type RunPlan struct {
	Implementer AgentCommand  `json:"implementer"`
	Reviewer    *AgentCommand `json:"reviewer,omitempty"`
	State       RunState      `json:"state"`
}

type AgentCommand struct {
	Name     string   `json:"name"`
	Argv     []string `json:"argv"`
	IsCustom bool     `json:"is_custom"`
}

type RunState struct {
	Version     int              `json:"version"`
	RunID       string           `json:"run_id"`
	StartedAt   time.Time        `json:"started_at"`
	UpdatedAt   time.Time        `json:"updated_at"`
	Implementer string           `json:"implementer"`
	Reviewer    string           `json:"reviewer"`
	NoReview    bool             `json:"no_review"`
	NoCommit    bool             `json:"no_commit"`
	Notify      string           `json:"notify,omitempty"` // off / end / phase
	RunDir      string           `json:"run_dir"`
	Phases      []PhaseRunRecord `json:"phases"`
}

type PhaseRunRecord struct {
	File            string   `json:"file"`
	Name            string   `json:"name"`
	Status          string   `json:"status"` // PhaseStatus
	ImplementAgent  string   `json:"implement_agent,omitempty"`
	BaseCommit      string   `json:"base_commit,omitempty"`
	ReviewBase      string   `json:"review_base,omitempty"`
	CommitBase      *string  `json:"commit_base,omitempty"`
	ImplementCommit string   `json:"implement_commit,omitempty"`
	ReviewCommit    string   `json:"review_commit,omitempty"`
	ImplementLog    string   `json:"implement_log"`
	ReviewReport    string   `json:"review_report"`
	CommandsLog     string   `json:"commands_log,omitempty"`
	DeniedCommands  []string `json:"denied_commands,omitempty"`
	DurationMS      int64    `json:"duration_ms"`
	ImplementDiff   string   `json:"implement_diff,omitempty"`
	ResumeStep      string   `json:"resume_step,omitempty"`
	Error           string   `json:"error,omitempty"`
}
```

## ネットワーク設定・ログ・秘密情報の検査（reifu 010・011）

`reifu scan --unpushed --json` は、検出で Exit 2 になる場合も単一オブジェクトを返す。

```json
{
  "target": "unpushed",
  "range": "origin/main..HEAD",
  "commits": 4,
  "findings": [
    {"rule":"home-path","severity":"error","path":"docs/x.md","line":12,"commit":"b1108f0","masked":"C:\\Users\\<ユーザー名>"}
  ],
  "errors": 1,
  "warnings": 0
}
```

`target` は `worktree` / `unpushed` / `range`。作業ツリーでは `range` と各検出の `commit` を省略し、`commits` は `0`。`findings` は空でも `[]`。`line` は追加行のみ、`path` はファイルに対応する検出のみ。範囲の `commit` は短縮 SHA。Exit 0 は検出なしまたは警告のみ、Exit 2 はエラーあり（`--strict` では警告ありも対象）、Exit 1 は Git や範囲の解決などの失敗で、診断は stderr に出る。

`sandbox network` の `--json` は `{"network_access":true,"changed":true,"synced":true}` を返す。照会と変更不要時は `changed` と `synced` がともに `false` で Exit 0。正本の読み取り・検証エラーは Exit 1 で stdout は空。書き込み後に同期がドリフト・衝突で止まった場合は正本の変更を保持し、`changed: true` と `synced: false` を返す。終了コード（ドリフト・衝突は Exit 2）と stderr は通常の同期と同じ。キーを足すときは、直前のメンバーの字下げ（なければ閉じ括弧の字下げ＋1 段）と、その行の改行（LF / CRLF）に合わせる。照会は読み取りだけなのでホームディレクトリでも行えるが、変更はほかの書き込み系コマンドと同じくホームディレクトリ直下を拒否する。

`status --json` には正本が存在する場合に `"sandbox": {"mode":"workspace-write","network_access":true}` が含まれる。`network_access` の省略時は `false`。正本が存在しない場合は `sandbox` を省略する。

`secret_scan_failed` はフェーズ識別情報、`step`（`implement_commit` / `review_commit`）、`errors`、`warnings`、`rule_counts`（ルール ID → 件数）。検出値・ファイル名は含まない。続く `phase_failed` は `status: "failed"`。

`reifu logs <dir> --json` は最新のラン記録を返す。フェーズ本文は `reifu logs <dir> --run <id> --phase <name>`、レビューは同じ引数に `--review` を付けて取得する。

## Codex の信頼（reifu 013）

- `status --json` の `codex` は `.reifu.jsonc` の `agents.targets` に `codex` があるときだけ出る: `{"codex":{"trust":"trusted"}}`。値は `trusted`・`untrusted`・`unknown`。
- `reifu codex trust <dir> --json` は、登録したら `{"trust":"trusted","changed":true,"config_path":"…","backup_path":"…"}` を返す（設定を新しく作ったときは `backup_path` なし）。信頼済みは `changed: false` で Exit 0。明示的な `untrusted` は `trust: "untrusted"` で Exit 1（書き換えない）。読み書きの失敗も Exit 1。
- `reifu run` は組み込みの Codex に `-c sandbox_workspace_write.network_access=<値>` と `-c approval_policy="<値>"` を渡すので、信頼していなくてもネットワークの設定は効く。`run_started` と `run_plan` に `codex_trust` が入る（Codex を使うときだけ）。

## プリセットの切り替え（reifu 014）

- `status --json` の `recommended_preset` は、`docs/design/01_project_overview.md` の最初の `<!-- reifu:preset=<name> -->` の値（記録がない・名前が不正なときは出ない）。`minimal` の Phase 0 でエージェントが書く。
- `reifu preset apply <name> <dir> --json` は `{"preset":"ts-electron","previous":"minimal","changed":true,"files":[…],"skipped":[…],"synced":true,"backup_path":".reifu.jsonc.bak"}` を返す。プリセットで決まるところ（許すコマンド・検査のコマンド・`AGENTS.md` の Development commands・`.gitignore`・生成時のままの `prompts/add_feature.md` など）だけを書き換え、直してあったファイルは `skipped` に入れて書き換えない。同じプリセットは `changed: false` で Exit 0。知らないプリセット・検査に通らない設定は何も書かずに Exit 1。書き換えのあとの sync が止まったときは `synced: false` と sync と同じ終了コード（2）。

## エージェントの信頼（reifu 018）

- `status --json` の `trust` は、`agents.targets` のエージェントと（`~/.gemini/antigravity-cli/` があれば）`agy` の信頼: `{"trust":{"claude":"trusted","codex":"unknown","gemini":"not_required","agy":"trusted"}}`。値は `trusted`・`untrusted`・`unknown`・`not_required`（Gemini CLI の `security.folderTrust.enabled` が無効）。
- `reifu trust <dir> --agent claude,codex --json` は `{"agents":[{"agent":"claude","trust":"trusted","changed":true,"config_path":"…","backup_path":"…"}, …]}` を返す。明示的な拒否（Gemini の `DO_NOT_TRUST`・Codex の `untrusted`）と読み書きの失敗はそのエージェントに `error` を入れ、ほかを続けて Exit 1。動いている Claude Code が `~/.claude.json` を書き戻して信頼が消えたときは、1 回だけやり直し、それでも消えれば「閉じてからやり直してください」の `error` になる。
- `run_started` と `run_plan` に `trust`（ランの組み込みの担当だけ）が入る。担当が信頼していなければ、reifu は診断に注意を出してランを続ける。Claude Code は信頼していないフォルダーで `permissions.allow` を無視し、許したコマンドも `requires approval` / `This workspace has not been trusted` で止まる。
- プリセットの `deny_commands` に `reifu trust*` があるので、エージェントからは呼べない。

## 利用の上限（reifu 016）

- `status --json` の `agent_limits` は上限中のエージェントがあるときだけ出る: `{"agent_limits":{"codex":{"detected_at":"…","until":"2026-11-29T14:30:00Z","message":"…"}}}`。`until` がないときは復帰する時刻が不明。上限は利用者ごと（`os.UserCacheDir()/reifu/agent-limits.json`）なので、どのプロジェクトでも同じ。
- 上限で止まったフェーズは、`logs --json` のフェーズの記録と `phase_failed` に `failure_kind: "usage_limit"`・`limit_agent`・`limit_until` が入る。上限中のエージェントでランを始めると、reifu は Exit 1 で断り、`--stream-json` では `run_failed` に同じフィールドが入る。
- `reifu limits clear <agent> --json` は `{"agent":"codex","cleared":true}` を返す（記録がなければ `cleared: false`）。組み込み以外のエージェントは Exit 1。プリセットの `deny_commands` に `reifu limits clear*` があるので、エージェントからは呼べない。

## ゲートと制限時間（reifu 017）

- `reifu run --timeout <時間>`（`90m` など）は、`.reifu.jsonc` の `workflow.step_timeout`（プリセットの既定は 30m・ts-web 45m・ts-electron 60m）を上書きする。時間切れで止まったフェーズは `failure_kind: "timeout"` と `timeout`（`30m0s`）を残し、`error` に `context deadline exceeded` が入る。
- ゲート（`workflow.gate_steps`・`gate_retries`・`gate_timeout`）は実装・レビューのコミットの前に reifu が動かす。手順は `implement_gate`・`review_gate`（イベントに `gate_command`・`attempt`）で、直させる呼び出しは `implement_gate_fix`・`review_gate_fix`。直しきれなければ `failure_kind: "gate_failed"`・`gate_command`・`gate_attempts` を残して Exit 2。
- `status --json` の `gate` は `{"gate":{"gate_steps":[["npm","run","test:e2e"]],"gate_retries":9,"gate_timeout":"15m0s"},"approved":{…},"approved_at":"…","is_approved":true}`。承認されていないゲートでは `reifu run` が Exit 1 で断る。承認は `reifu gate approve [dir]`（プリセットの `deny_commands` に `reifu gate approve*` があり、エージェントからは呼べない）。

## バージョンの確認と更新（reifu 012）

- `reifu version --json` の `version` は現在の版。開発ビルドでは `dev` の場合がある。
- `reifu version --check --json` は `{"current":"0.9.0","latest":"0.9.1","update_available":true,"url":"https://github.com/withnic/reifu/releases/tag/v0.9.1","comparable":true}` を返す。比較できない版では `comparable` と `update_available` は偽。取得失敗は Exit 1 で診断は stderr。
- `reifu update --json` は `{"from":"0.9.0","to":"0.9.1","updated":true,"path":"..."}` を返す。最新の場合は Exit 0 で `updated: false`。チェックサム不一致や配置先を更新できない場合は Exit 1 で診断は stderr。コンパニオン側でラン中の更新を防ぐ。

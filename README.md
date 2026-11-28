# shikiban（式盤）

shikiban は、reifu のプロジェクト作成、設計の対話、コミット、実装とレビューを一つの画面から進める Windows 向けアプリです。プロジェクトの段階と、実装中のランの進み具合を表示します。

## 動作環境

- Windows 10 22H2 以降、または Windows 11（x64）
- Microsoft Edge WebView2 Runtime
- Git for Windows と reifu。通常は両方の実行ファイルを PATH に追加します
- 利用する AI エージェントやエディター。対話には Windows Terminal を推奨します

## ビルド

Rust stable、Visual Studio Build Tools の C++ ビルドツールと Windows SDK、Node.js 20.19 以降の 20 系または 22.12 以降が必要です。

```powershell
npm ci
npm run tauri build
```

通常のビルドでは `target/release/bundle/nsis/` に NSIS インストーラーが生成されます。初回は Tauri が必要なバンドルツールを取得します。

## 使い方

1. 起動すると、左側に登録済みプロジェクトとワークスペースフォルダー直下の reifu プロジェクトが表示されます。「フォルダーを追加」で既存フォルダーも登録できます。
2. 「New」で親フォルダー、名前、プリセットを指定し、作成内容を確認してから「作成」を押します。reifu プロジェクトと Git リポジトリが作られます。既存のフォルダーに reifu を入れるには「reifu を導入」を使います。
3. エージェントを選んで「Phase 0 開始」を押します。外部ターミナルで、選択したエージェントがプロジェクトを作業ディレクトリとして起動し、設計用の最初の指示を受け取ります。
4. 設計が終わったら shikiban に戻り、「設計をコミット」でコミット対象とメッセージを確認します。
5. 「run 開始」で実装担当とレビュー担当を選びます。前回の続きから再開する場合は `--resume` を選びます。進捗とログはランのプロジェクトに表示され、別のプロジェクトに切り替えてもランは続きます。「中止」で停止できます。
6. 完了後は「機能追加を始める」で次の設計を開始できます。reifu パネルでは状態確認・同期・リンク修復ができ、「エディターで開く」やツリーのフォルダーの右クリックから作業を始められます。

## 設定

歯車からワークスペースフォルダー、ターミナルの起動先、実行ファイル、ツリーの表示、エージェントとエディターの有効・無効を変更できます。変更は保存時に反映されます。エージェントやエディターを追加したり、最初の指示を書き換えたりするには「設定ファイルを開く」を使い、編集後に「再読み込み」を押します。

設定ファイルは `%APPDATA%\shikiban\config.toml` です。省略した項目には内蔵の既定値が入ります。ファイルが壊れている場合は画面に理由が表示されます。ファイルを修正して再読み込みすると、画面から保存できるようになります。

```toml
version = 1

[general]
reifu_path = ""
git_path = ""
launcher = "windows_terminal"
workspace_dirs = [] # 例 ['C:\Users\me\projects']

[tree]
hidden = [".git", "node_modules", "target", ".reifu"]

[prompts]
phase0 = "Read prompts/phase0.md and follow the instructions in it."
add_feature = "Read prompts/add_feature.md and follow the instructions in it."

[[agents]]
id = "claude"
name = "Claude"
command = ["claude"]
prompt_args = ["{prompt}"]
enabled = true

[[editors]]
id = "cursor"
name = "Cursor"
command = ["cursor"]
enabled = true
```

| キー | 設定内容 |
| --- | --- |
| `version` | 設定の形式バージョン。現在は `1` |
| `general.reifu_path` / `general.git_path` | 実行ファイルのローカル絶対パス。空欄なら PATH |
| `general.launcher` | `windows_terminal` または `console`。Windows Terminal が見つからない場合もコンソールで起動 |
| `general.workspace_dirs` | 直下の reifu プロジェクトを一覧に追加するフォルダーの絶対パス |
| `tree.hidden` | ツリーで非表示にする名前。完全一致で判定 |
| `prompts.phase0` / `prompts.add_feature` | Phase 0 と機能追加の対話に渡す最初の指示 |
| `[[agents]]` / `[[editors]]` | `id` は識別子、`name` は表示名、`command` は実行ファイルと固定引数の配列、`enabled` は有効・無効 |
| `agents.prompt_args` | `command` の後ろに付ける引数。`{prompt}` を最初の指示に置き換える。空配列なら指示なしの起動だけが可能 |

内蔵のエージェントは Claude、Codex、Gemini、Antigravity、エディターは Zed、VS Code、GoLand です。同じ `id` の定義を記述すると、その内蔵定義が置き換わります。別の `id` の定義は追加されます。上の Cursor の例では `cursor` が PATH に必要です。エディターのコマンドにはプロジェクトのパスが最後の引数として渡ります。

## 既知の制約

- Windows 専用です。UNC パス（`\\server\share` や `\\wsl$\...`）上のプロジェクトには対応していません。
- Phase 0 などの対話は外部ターミナルで行います。対話を終えたら shikiban に戻ると段階が更新されます。
- 実行中のランがあると終了確認が表示されます。終了を選ぶと全ランを中止し、最大 10 秒待ってから、残っている reifu プロセスを強制終了します。

詳しい仕様と受け入れ状況は [MVP チェックリスト](docs/specs/001_initial_mvp.md) を参照してください。

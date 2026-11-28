# Phase 9: 初回起動時のセットアップ — 確認と導入の処理（`docs/specs/005_first_run_setup.md` の前半）

## 1. 参照ドキュメント（実装前に必読）

* `AGENTS.md`
* `docs/specs/005_first_run_setup.md`（本機能の仕様と受け入れ基準。本フェーズの担当は §2 に挙げたもの）
* `docs/specs/003_auto_detect_executables.md`（実行ファイルの解決。本機能はこれを使い、既知の場所の表を広げる）
* `docs/design/02_data_modeling.md`（§1 ビジネスルール、§3 バリデーション、§5.2 エラー）
* `docs/design/03_architecture.md`（§2 コンポーネント、§4 セキュリティ境界、§5 テスト戦略、§6 ADR）
* 既存の実装: `crates/shikiban-core/src/executables.rs`、`crates/shikiban-infra/src/exec.rs`、`crates/shikiban-infra/src/git_client.rs`、`crates/fake-reifu/`（テスト専用バイナリの作り方）
* プロジェクト外（`../reifu` など）のファイルは読まない（ヘッドレス実行では読み取りが拒否されてランが止まる）。

## 2. 今回の実装タスク

本フェーズは Rust の `shikiban-core` と `shikiban-infra` だけを扱う。IPC・UI・README は Phase 10 で行う。

1. `shikiban-core`:
   * セットアップの項目（仕様 §3.2）の種類・必須か任意か・入れ方（winget の ID・npm のパッケージ名）を定数の表として持つ。
   * 確かめた結果から各行の状態（`ok` / `missing` / `installing` / `failed` / `unavailable`）と「必須が欠けているか」を決める純粋関数（エージェントは有効なもののうち 1 つ見つかれば足りる）。
   * winget の引数の組み立て（仕様 §3.4。Build Tools の override、成功として扱う終了コード）。
   * Git の名前とメールアドレスの検証と `git config --global` の引数の組み立て（仕様 §3.5）。
   * reifu のリリースの JSON から arch に合う zip と `checksums.txt` を選ぶ処理、`checksums.txt` の解析、許可するホストの判定（仕様 §3.6）。
   * `PATH` の組み立て: マシン → ユーザーの順につなぐ、`%VAR%` の展開、`.cargo\bin` と `%APPDATA%\npm` の追加、ユーザーの `PATH` の末尾への追加（既にあれば足さない・末尾の `;`）（仕様 §3.6・§3.7）。
   * 既知の場所の表に `cargo` / `rustup` / `go` / `node` / `npm` / `wt` / `winget` と `%LOCALAPPDATA%\Programs\reifu\reifu.exe` を足す（仕様 §3.2・§3.4）。
2. `shikiban-infra`:
   * 各項目を確かめる処理（003 の解決、`git config --global --get`、vswhere）。
   * 導入の実行: winget と npm の子プロセス（出力を行単位で渡すコールバック、中止、60 分の上限）、rustup の toolchain の導入。一度に 1 つだけ実行できるようにする。
   * reifu の取得: HTTPS の取得（リダイレクトは許可したホストだけ、5 分の上限）、SHA-256 の照合、zip から `reifu.exe` だけを取り出す（`..`・絶対パスの拒否、100 MB の上限）、一時ファイルからの置き換え。
   * レジストリの読み書き（`HKLM` / `HKCU` の `Environment` の `Path`、値の種類を保つ）と `WM_SETTINGCHANGE` の送信、shikiban のプロセスの `PATH` の置き換え。
   * 通信・レジストリ・子プロセスは trait で差し替えられるようにし、テストでは本物を使わない。
3. 新しい依存を足してよいのは、HTTPS の取得（rustls を使うもの。OpenSSL に依存しないこと）・SHA-256・zip の展開・レジストリの読み書きに要るものだけ。足したら `scripts/third-party-licenses.ps1` で `THIRD_PARTY_LICENSES.md` を作り直す。`about.toml` の `accepted` にないライセンスが出たら、そのライセンスが MIT の配布と両立するかを確かめてから足し、判断を ADR に書く。

## 3. テスト要件

* 仕様 §4 の受け入れ基準のうち、次の項目のテストをすべて足す: 項目の判定、必須の判定、winget の引数、Git の名前・メールアドレス、reifu の取得、ユーザーの `PATH` への追加、`PATH` の取り直し、導入の流れ、既知の場所の表。
* 導入の流れの結合テストには、偽の winget（テスト専用のバイナリ。`crates/fake-reifu` と同じ形）を使う。引数を記録し、シナリオで終了コードと出力を変えられるようにする。
* テストで本物の winget・npm・rustup・GitHub・レジストリに触れない。実際の環境変数と `PATH` を変えない。
* 一時ディレクトリに偽の `LOCALAPPDATA` などを作り、本物の Program Files を当てにしない。

## 4. 完了条件

* `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`npm run typecheck`、`npm test`、`npm run tauri build -- --no-bundle`、`reifu hook verify` がすべて通ること。
* `scripts/third-party-licenses.ps1 -Check` が通ること（依存を足した場合）。
* 失敗時は AGENTS.md の 3 段階エスカレーション修復ループ（各段階 3 回、計 9 回まで）で直す。9 回で解決しなければ `BLOCKED_REPORT.md` に試した内容と根本原因をまとめて終了する。
* テストのアサーションの緩和・削除・スキップで通したことにしない。
* 一時ファイル・デバッグ出力を残さない。
* `docs/specs/005_first_run_setup.md` の、本フェーズで済んだ項目を `- [x]` にする。
* `docs/design/03` の ADR に、日付付きで判断を足す（使ったクレートとその理由、通信を Rust 側に置く理由）。
* コミットは実行環境が行うので、このフェーズでは自分でコミットしない。

## 5. 完了時の出力

* 変更・追加したファイルの一覧
* 足した依存とそのライセンス
* 各検証コマンドの結果
* Phase 10 で使う公開 API（関数・型）の一覧

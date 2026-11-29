# 009_network_investigate_updates — ネットワークの確認・原因の調査・種類の表示・公開前のチェック・更新の知らせ

## 1. 背景・目的

2026-11-29 の Surface での手動確認（Release `v0.1.1`）で、`ts-electron` のプロジェクトの Phase 1 が `BLOCKED` で止まった。reifu のプリセットの既定が `sandbox.network_access: false` で、Codex の sandbox が `npm install` の接続を止めていた。`BLOCKED_REPORT.md` を読むまで原因が分からず、直し方（`.reifu.jsonc` を直して `reifu sync`）も利用者には分からない。初めて使う人ほどここで止まる。

reifu 側は次を足す（reifu の仕様書 010〜012）。shikiban はこれらを呼んで画面に出す。

* 010: `reifu scan [--unpushed] [--json]`（秘密情報と個人情報を探す）。ランのコミットの前と `hook verify` でも探す。
* 011: プリセットの既定を `network_access: true` にする。`reifu sandbox network on|off [--json]`、`reifu status --json` の `sandbox.network_access`。
* 012: `reifu version --check [--json]`、`reifu update [--json]`。

あわせて、次を足す。

* 一覧と見出しにプロジェクトの種類（プリセット）を出す。今は Minimal・Go CLI・Rust CLI・TypeScript Electron のどれかが分からない。
* reifu と shikiban 自身の新しい版を知らせ、押して更新できるようにする。古い reifu のままだと、上の機能が理由の分からない失敗になる。

## 2. スコープ

### In-Scope
* ランの前のネットワークの確認
* 止まったフェーズの「原因を調べる」
* プロジェクトの種類の表示
* 公開前のチェックの画面
* reifu の最低バージョン・新しい版の知らせ・更新
* shikiban 自身の新しい版の知らせ・更新（Tauri の更新の機能と署名）
* `README.md`、設計書（`docs/design/01`〜`03`）、`docs/manual/001_e2e_checklist.md`、`docs/reference/reifu_cli.md` の更新

### Out-of-Scope
* `git push` を shikiban から実行すること（公開前のチェックは見せるだけ）
* 見つかった秘密情報を shikiban が書き換えること
* winget・npm で入れたもの（Git・Node.js・Rust・エージェント）の新しい版の知らせ
* 勝手に更新すること（reifu も shikiban も、押したときだけ）
* Windows の通知（画面の右下）を出すこと

## 3. 詳細仕様

### 3.1 ランの前のネットワークの確認

* ラン（`start_run`）を始める前に、`reifu status --json` の `sandbox.network_access` を読む。
* `false` で、プリセットが `go-cli`・`rust-cli`・`ts-web`・`ts-electron` のときは、始める前に確かめのダイアログを出す。
  > このプロジェクトでは、エージェントがネットワークに出られません（`sandbox.network_access: false`）。npm・cargo・go などで依存をダウンロードできず、止まることがあります。ネットワークを許しますか？
  > 危ない操作（`git push`・`rm -rf` など）は、`.reifu.jsonc` の `deny_commands` と sandbox で止めたままです。
  * 「許して始める」: `reifu sandbox network on --json` を呼び、成功したらランを始める。失敗したらエラーを出し、ランは始めない。
  * 「このまま始める」: 変えずに始める。このプロジェクトでは、アプリを終了するまで同じ確かめを出さない。
  * 「やめる」: 始めない。
* `true`・`minimal`・プリセットが分からないとき・`sandbox` が出力にない（古い reifu）ときは、確かめずに始める（古い reifu は §3.5 で知らせる）。

### 3.2 「原因を調べる」

* フェーズが `BLOCKED`（`BLOCKED_REPORT.md` あり）か `failed` のとき、そのフェーズの行（または今のランの表示）に「原因を調べる」を出す。
* 押すと、まず shikiban が次を自分で見分ける（ファイルを読むだけ。エージェントは起動しない）。
  * **ネットワーク**: `BLOCKED_REPORT.md` かそのフェーズの最新のログ（`reifu logs` で取れるもの）に、`EACCES`・`ENOTFOUND`・`ECONNREFUSED`・`ETIMEDOUT`・`EAI_AGAIN`・`getaddrinfo`・`network is unreachable`・`failed to fetch`・`Could not resolve host`・`dial tcp` のどれかがあり（大文字・小文字は区別しない）、`sandbox.network_access` が `false` のとき。
    > ネットワークが許されていないのが原因の可能性が高いです。
    * 「ネットワークを許して続ける」: `reifu sandbox network on --json` を呼び、成功したら `BLOCKED_REPORT.md` を消して（中身はダイアログに出したあと、確かめてから消す）、同じフェーズからランを続ける（今の「再開」と同じ）。
  * **秘密情報**: フェーズの理由が reifu の `secret_scan_failed` のとき。
    > 秘密情報か個人情報が見つかったので、コミットしていません。
    * 見つかったものを §3.4 と同じ表で出す（`reifu scan --json`。作業ツリーの変更）。直したら「再開」で続ける。
* 見分けられないとき、または「エージェントに調べさせる」を押したときは、既定のエージェントを調べる役として起動する（今の `launch_agent` の `PromptKind` に `Investigate` を足す。設定の `[prompts]` に `investigate` を足す）。
  * 既定の文: 「`BLOCKED_REPORT.md`（あれば）、`reifu logs` で見られる最新のランのそのフェーズのログとレビュー、`.reifu.jsonc`、そのフェーズのプロンプト（`prompts/phases/`）を読み、止まった原因と直し方を日本語で報告してください。ファイルは変更しないでください。」にフェーズ名を足したもの。
  * 起動の仕方・境界・`prompt_args` がないエージェントの扱いは、今の Phase 0 の指示と同じ。

### 3.3 プロジェクトの種類

* `.reifu.jsonc` の `project.preset` を読み、一覧の各行と、開いているプロジェクトの見出しに出す。
  | `preset` | 表示 |
  |---|---|
  | `minimal` | Minimal |
  | `go-cli` | Go CLI |
  | `rust-cli` | Rust CLI |
  | `ts-web` | TypeScript Web |
  | `ts-electron` | TypeScript Electron |
  | そのほか | 値をそのまま（64 文字まで） |
  | なし・読めない | 出さない |
* 読むのは shikiban 側の JSONC の読み取りでよい（reifu を呼ばない）。一覧を出すたびに全プロジェクトの reifu を起動しないため。

### 3.4 公開前のチェック

* 開いているプロジェクトに「公開前のチェック」を出す。押すと `reifu scan --unpushed --json` を呼び、結果を出す。
  * 見つかったもの: ファイル・行・コミット・ルール・伏せた値・重さ（error / warning）の表。秘密の値そのものは出さない（reifu が伏せたものだけを出す）。
  * 何もなければ「見つかりませんでした（<range>、<commits> 件のコミット）」。
  * 上流がない・Git でない・reifu が古いなどで失敗したら、reifu のメッセージを出す。
* 表の下に「見つかったものは、コミットをやり直さないと履歴に残ります。push する前に直してください」と出す。直し方の手順は出さない（Out-of-Scope）。
* push はしない。ボタンも出さない。

### 3.5 reifu の最低バージョンと新しい版

* shikiban に、必要な reifu の最低バージョンを定数で持つ（reifu の 010〜012 が入った最初の版 `0.9.0`）。
* セットアップの確認（起動時・「再確認」）で `reifu version --json` を読み、最低バージョンより古ければ、セットアップ画面の reifu の行を「更新が必要（今 vX、vY 以上が必要）」にし、「更新する」を出す。メインの画面の上の欄にも出す（見送れない）。
  * 「更新する」: reifu が `version --check` を持っていれば `reifu update --json`、持っていなければ（古い reifu）今の初回の導入と同じダウンロードで上書きする。
* 最低バージョン以上なら、起動時に 1 回と「再確認」のときに `reifu version --check --json` を呼ぶ。`update_available` が `true` なら、メインの画面の上の欄に出す。
  > reifu の新しい版 v0.8.1 があります（今 v0.8.0）［更新する］［今回は見送る］
  * 「更新する」: `reifu update --json` を呼ぶ。終わったら「reifu を v0.8.1 に更新しました」。失敗したら reifu のメッセージ。
  * 「今回は見送る」: その版の知らせを出さない（見送った版を `state` に保存する）。それより新しい版が出たら、また出す。
  * 確かめに失敗した（ネットワークがない・GitHub が応答しない）ときは何も出さない。
* ラン中・セットアップの導入中は「更新する」を押せず、「ランが終わってから更新できます」「導入が終わってから更新できます」と出す。
* 古い reifu で使えない機能（§3.1 の「許して始める」・§3.2 の「ネットワークを許して続ける」・§3.4）は、押したときに「reifu を更新してください（vY 以上が必要）」と出す。

### 3.6 shikiban 自身の新しい版

* Tauri の更新の機能（`tauri-plugin-updater`。依存を足すときは最新の安定版を正確なバージョンで指定し、ライセンスの一覧を更新する）を使う。
  * 公開鍵: `tauri.conf.json` の `plugins.updater.pubkey` に次を入れる（公開してよい値）。
    `dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyOTg3MTJBOTVDOUQwMDYKUldRRzBNbVZLbkdZNHZaaVRVeDlld053aGdYbGlnMVhCakxZL3N0d2dNZkZHVmFoaytJUlJ1enEK`
  * 更新の情報の場所: `https://github.com/withnic/shikiban/releases/latest/download/latest.json`。
  * `bundle.createUpdaterArtifacts` を `true` にする。インストーラーの署名（`.sig`）と `latest.json` を Release に足す。
* CI（`.github/workflows/release.yml`）:
  * `npm run tauri build` に、Secrets の `TAURI_SIGNING_PRIVATE_KEY` と `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` を環境変数で渡す。ほかのステップには渡さない。ログに出さない。
  * `latest.json` を作って（版・日付・Windows x64 のインストーラーの URL と `.sig` の中身）、インストーラー・`.sig`・`checksums.txt` と一緒に Release に上げる。`checksums.txt` には `.sig` と `latest.json` も入れる。
  * 署名のファイルがなければ失敗させる。
* 起動時に 1 回と、設定画面の「更新を確かめる」で確かめる。新しい版があれば、メインの画面の上の欄に出す。
  > shikiban の新しい版 v0.1.4 があります（今 v0.1.3）［更新して再起動］［今回は見送る］
  * 「更新して再起動」: ダウンロード・署名の確認・インストーラーの起動・終了を、Tauri の更新の機能で行う。署名が合わなければ入れずにエラーを出す。
  * 「今回は見送る」: §3.5 と同じく、その版を出さない。
  * ラン中・セットアップの導入中は押せない（§3.5 と同じ一言）。
  * 確かめに失敗した（ネットワークがない・リポジトリが非公開で取れない）ときは何も出さない。設定画面の「更新を確かめる」のときだけ「確かめられませんでした」と出す。
* 上の欄に知らせが複数あるときは、セットアップ（必須の不足・導入中）→ reifu の更新が必要 → reifu の新しい版 → shikiban の新しい版 の順に並べる。

## 4. 受け入れ基準

- [ ] `network_access: false` で依存をダウンロードするプリセットなら、ランの前に §3.1 の確かめが出る。「許して始める」で `reifu sandbox network on` を呼んでから始める。「このまま始める」でその後は出ない。「やめる」で始めない。`true`・`minimal`・古い reifu では出ない（偽の reifu を使うバックエンドのテストと UI のテスト）
- [ ] `BLOCKED`・`failed` のフェーズに「原因を調べる」が出る。§3.2 のネットワークの文字列と `false` で、ネットワークの案内と「ネットワークを許して続ける」が出る。押すと設定を変え、`BLOCKED_REPORT.md` を消し、同じフェーズから続ける
- [ ] `secret_scan_failed` のときは、見つかったものの表が出る
- [ ] 見分けられないとき・「エージェントに調べさせる」で、`Investigate` の指示でエージェントが起動する（偽の起動で確かめる）。設定の `[prompts].investigate` が使われる
- [ ] 一覧と見出しに §3.3 の表のとおり種類が出る。読めないときは出ない
- [ ] 公開前のチェックが `reifu scan --unpushed --json` の結果を表で出し、値そのものを出さない。何もないとき・失敗したときの表示が §3.4 のとおり
- [ ] reifu が最低バージョンより古いと「更新が必要」が出て見送れない。新しい版の知らせ・「更新する」・「今回は見送る」（その版だけ）が §3.5 のとおり動く。ラン中・導入中は押せない
- [ ] shikiban の更新: `tauri.conf.json` に公開鍵と場所が入り、更新の知らせ・「今回は見送る」・ラン中に押せないことが §3.6 のとおり動く（更新の機能は差し替えてテストする）。確かめの失敗で何も出ない
- [ ] CI で `.sig` と `latest.json` が作られて Release に上がる（ワークフローの変更。実際の確認は手動確認で、タグの push のあとに Release の中身を見る）。秘密鍵がビルドのステップ以外に渡らない
- [ ] 上の欄の並びが §3.6 のとおり
- [ ] 005〜008 の既存のテストが通る
- [ ] `README.md`・設計書・`docs/manual/001_e2e_checklist.md`・`docs/reference/reifu_cli.md` に書かれている

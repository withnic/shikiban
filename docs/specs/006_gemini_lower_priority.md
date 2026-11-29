# 006_gemini_lower_priority — Gemini を目立たせない（既定で無効・最後に並べる・セットアップ画面では条件付きで出す）

## 1. 背景・目的

Google の AI コーディングエージェントには Gemini CLI（`gemini`）と Antigravity CLI（`agy`）がある。2026-11-29 に、Gemini CLI を入れて Google アカウントでログインしようとしたところ「サポートしていない」と拒否された。個人の Google アカウントで使えるのは Antigravity で、Gemini CLI は API キー（Google AI Studio・Vertex AI）を持つ人向けになっている。

shikiban は今、Gemini を Claude・Codex・Antigravity と並ぶ内蔵エージェントとして扱い、初回のセットアップ画面でも npm で入れる行を出している。これでは、多くの人が使えないものを勧めることになり、Gemini と Antigravity のどちらを選べばよいかも分かりにくい。

本仕様では Gemini を消さずに目立たせないようにする。API キーで Gemini CLI を使っている人は、今までどおり使える。

## 2. スコープ

### In-Scope
* 内蔵エージェントの並び順と、Gemini の既定の有効・無効
* 初回のセットアップ画面での Gemini の行の出し方
* `README.md`、設計書（`docs/design/01`〜`03`）、`docs/manual/001_e2e_checklist.md` の更新

### Out-of-Scope
* Gemini の内蔵エージェント定義の削除
* reifu の変更（reifu 側は別に README・HOWTO を直す）
* Antigravity の扱いの変更
* API キーの値の読み取り・保存・検査

## 3. 詳細仕様

### 3.1 内蔵エージェント

* 並び順を Claude → Codex → Antigravity → Gemini にする（Gemini を最後にする）。設定画面のトグル、エージェントの起動のメニュー、ラン（実装・レビュー）の担当の候補など、内蔵エージェントの順で並ぶところはすべてこの順になる。
* Gemini の既定を `enabled: false` にする。ほかの 3 つは今までどおり `enabled: true`。
  * 設定画面で有効にすれば、今までどおり使える。
  * 設定の保存は今と同じく内蔵の定義との差分だけなので、Gemini を有効にした人の設定には `enabled: true` が残る。今まで何も変えていない人は、更新後に Gemini が無効になる（1.0 より前なので移行の処理は持たない）。
* 無効なエージェントの扱い（メニューや候補に出さない）は今と同じ。

### 3.2 初回のセットアップ画面

* Gemini の行は、次のどれかのときだけ出す。どれでもなければ行を出さない。
  1. 環境変数 `GEMINI_API_KEY` か `GOOGLE_API_KEY` があり、値が空でない（Gemini CLI が API キーで使う変数。AI Studio と Vertex AI）。
  2. `gemini` がすでに見つかる（003 の解決と同じ）。
  3. 設定で Gemini が有効になっている。
* 環境変数は「空でない値があるか」だけを見る。値を読み出して保持したり、ログ・画面・IPC の応答に出したりしない。環境変数はセットアップ画面を開くたび（「もう一度調べる」を含む）に、005 と同じくレジストリから読み直した環境で見る。
* 行を出すときは、ほかのエージェントの行の後（最後）に置き、「API キー（`GEMINI_API_KEY` など）で使う人向け。Google アカウントでのログインは Antigravity を使う」という一言を添える。
* 行を出さないとき、「AI エージェントを 1 つ以上」の必須の判定に Gemini は数えない。
* 行から Gemini を入れたときは、設定で Gemini を有効にする（入れたのに使えない状態にしない）。

### 3.3 文書

* `README.md`: 内蔵エージェントの並びを Claude / Codex / Antigravity / Gemini にし、Gemini は既定で無効で、API キーで Gemini CLI を使う人向けだと書く。初回のセットアップ画面の説明の Gemini も同じ扱いにする。
* 設計書（`02` の内蔵エージェント定義、`03` の ADR に日付付きで判断）と `docs/manual/001_e2e_checklist.md` を合わせる。

## 4. 受け入れ基準

- [x] 内蔵エージェントが Claude → Codex → Antigravity → Gemini の順で、Gemini だけ既定で `enabled: false`（単体テスト）
- [x] 設定で Gemini を有効にして保存すると `enabled: true` が残り、読み直しても有効のまま（単体テスト）
- [x] セットアップ画面の Gemini の行: 環境変数なし・未導入・無効なら出ない。`GEMINI_API_KEY` か `GOOGLE_API_KEY`（空でない値）・導入済み・有効のどれかで出る。空の値では出ない（単体テスト。環境はテストの中で組み立てて渡し、実際の環境変数を変えない）
- [x] 行を出さないとき、必須の判定（エージェント 1 つ以上）で Gemini を数えない
- [x] 環境変数の値が、セットアップの状態・IPC の応答・ログに入らない（テストで、値に入れた目印の文字列がどこにも出ないことを確かめる）
- [x] 行から Gemini を入れると設定で有効になる（偽の npm を使う結合テスト）
- [x] UI: Gemini の行が最後に並び、一言が出る。行を出さない状態では DOM にない（UI のテスト）
- [x] 既存のテストが通る。並び順や既定の有効・無効を前提にしたテストは、本仕様に合わせて期待を直す（緩めない）
- [x] `README.md`・設計書・`docs/manual/001_e2e_checklist.md` に書かれている

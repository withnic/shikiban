# 013_agent_trust — New とラン前の信頼の確認を、全エージェントに広げる（reifu 018）

## 1. 背景・目的

shikiban 010 §3.4 は Codex の信頼だけを聞いていた。reifu 018 で、Claude Code・Codex・Gemini CLI・Antigravity の信頼を確かめて登録できる（`status --json` の `trust`、`reifu trust --agent … --json`）。Claude Code は信頼していないフォルダーで `permissions.allow` を無視するので、プリセットが許すコマンドも承認待ちになり、ランが進まない。確認を全エージェントに広げる。

## 2. スコープ

### In-Scope
* New のあとと、ランを始める前の信頼の確認（1 つのダイアログでまとめて聞く）
* 「原因を調べる」で、Claude Code の信頼が原因の停止を見分けて、信頼して再開する
* `trust` のない reifu では、010 の Codex だけの確認のまま

### Out-of-Scope
* エージェントの画面を開いて信頼させること
* Gemini CLI の `folderTrust` を切り替えること
* 明示的な拒否（Gemini の `DO_NOT_TRUST`・Codex の `untrusted`）を書き換えること

## 3. 詳細仕様

### 3.1 聞くエージェント

* 聞くのは「これから使うエージェント」で、`status --json` の `trust` が `unknown` のものだけ。
  * New のあと: Phase 0 で開くエージェント（プロジェクトの画面で選んでいるエージェント。reifu の名前に直す）。
  * ランを始める前: そのランの実装担当・レビュー担当（レビューなしなら実装担当だけ）。再開（`recovery`）では聞かない。
* `untrusted` のものは聞かずに知らせる（`codex-trust-warning` と同じトースト）: 「<agent> の設定で、このプロジェクトは信頼しないことになっています」。ランの前に未信頼のものを聞くときは、`untrusted` の知らせは聞いたあとの呼び直しで出す。
* `trusted`・`not_required` と、`trust` に出ていないエージェント（`is_custom` など）は聞かない。

### 3.2 ダイアログ

* 題は「エージェントの信頼」。「次のエージェントが、このプロジェクトをまだ信頼していません」と未信頼のエージェントを並べ、信頼していないと何が効かないか（Claude Code は許可したコマンドが承認待ちになる、Codex は `.codex/` と rules が効かない、Gemini CLI は `.gemini/settings.json` を読まない、Antigravity は開くたびに聞く）を出す。
* 「信頼する」は `reifu trust <dir> --agent <未信頼のもの> --json` を呼ぶ。失敗したエージェントがあれば、そのエージェントと reifu の理由（Claude Code の「閉じてからやり直してください」など）をエラーで出す。成功したものは登録済みのまま。
* 「今はしない」は、プロジェクトとエージェントの組ごとに、アプリの終了まで覚える。エージェントの組が変わったら、新しいものだけ聞く。
* ランの前では、どちらを選んでもランを始める（失敗したときはエラーを出して始めない）。

### 3.3 バックエンド

* core: `StatusReport.trust`（`BTreeMap<String, AgentTrust>`。`trusted`・`untrusted`・`unknown`・`not_required`、知らない値は `unknown`）。`TrustReport`（`agents[]` の `agent`・`trust`・`changed`・`config_path`・`backup_path`・`error`）。
* infra: `ReifuClient::trust_agents(path, dir, agents)` は `reifu trust <dir> --agent a,b --json` を呼ぶ。Exit 1 でも JSON があれば結果を返す。名前は `LIMIT_AGENTS` の 4 つだけ。
* `reifu_run_start` は、`trust` があれば 3.1 のとおりに `confirm_trust`（`{"confirm_trust":{"agents":[…]}}`）を返す。UI が聞いたあとは `trust_prompt_handled: true`（`codex_prompt_handled` から改名）で呼び直す。`trust` がなければ 010 の Codex の確認のまま。
* `reifu_agent_trust_status(project)` は `trust` を返す（ないときは `null`）。`reifu_trust_agents(project, agents)` は `TrustReport` を返す。

### 3.4 原因を調べる

* 止まったフェーズのログか `BLOCKED_REPORT.md` に Claude Code の未信頼の文字列（`this workspace has not been trusted`）があり、ランの担当に `claude` がいて、`trust.claude` が `trusted` でなければ、`cause: "agent_trust"`（`recovery`・`agents: ["claude"]`）を返す。ネットワークの判定より先に調べる。
* 「信頼して続ける」は `RunRecovery.trust_agents` を付けて再開する。バックエンドは `reifu trust --agent …` で登録し、未コミットの変更を許して、報告書を消してから同じフェーズから再開する（010 の Codex と同じ流れ。ネットワークの設定は変えない）。

## 4. 受け入れ基準

- [x] New のあとは Phase 0 で開くエージェントだけが聞かれる。ほかの有効なエージェントは出ない
- [x] 実装担当 Claude・レビュー担当 Codex のランで、両方が未信頼なら 1 つのダイアログに 2 つ出る。「信頼する」で両方が登録される。全部が信頼済みならダイアログは出ない
- [x] 一部だけ失敗したら、成功したものは登録済みのまま、失敗の理由が出る
- [x] 「今はしない」のあと、同じ組では聞かれない。新しいエージェントだけ聞かれる
- [x] Claude の未信頼で止まったランで「信頼して続ける」が出て、同じフェーズから再開する
- [x] `trust` のない reifu では 010 の動きのまま
- [x] README・設計書・手動確認の手順に書かれている

## 5. 未確認のこと

* Claude Code に外から書いた信頼で、次の `claude -p` から `permissions.allow` が効くか（reifu 018 §5。手動の確認表に足す）。

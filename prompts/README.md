# Prompts — shikiban 実行ガイド（人間向け）

このフォルダは AI エージェントへ渡すプロンプトを管理します。

* `phase0.md` — 【初回・対話】仕様整理、`docs/design/` と `prompts/phases/01_*.md`〜 を生成
* `add_feature.md` — 【追加開発・対話】新仕様 `docs/specs/NNN_*.md` 作成、`docs/design/` 更新、追加フェーズ生成
* `review.md` — 【レビュー】各フェーズ実装後の品質・セキュリティ確認と `docs/design/` への知見還元
* `phases/` — 【自動実行キュー】`01_xxx.md`, `02_xxx.md` ... の実装フェーズ専用（`*.md` でそのまま順番実行可能）

---

## フェーズをまとめて実行する

`prompts/phases/*.md` をファイル名順に実装し、各フェーズで実装 → ローカルコミット → レビュー → ローカルコミットを実行します。

```sh
reifu run --implementer codex --reviewer claude
reifu run --implementer agy --reviewer codex
reifu run --resume
reifu logs
reifu logs --review
reifu logs -f
```

停止した場合は `reifu logs` で進捗を確認し、原因を解消してから `--resume` で再開します。自動実行時は reifu がコミットするので、フェーズプロンプトからコミット指示を外してください。

## 1 フェーズを手動で実行する

実装後に差分を確認してコミットし、レビュー後に修正があれば別のコミットにします。

**PowerShell**

```powershell
Get-Content -Raw prompts/phases/01_foundation.md | codex exec -s workspace-write -
Get-Content -Raw prompts/review.md | claude -p
```

**bash / zsh**

```sh
codex exec -s workspace-write - < prompts/phases/01_foundation.md
claude -p < prompts/review.md
```

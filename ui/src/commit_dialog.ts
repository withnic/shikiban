import { commitApply, commitPreview, presetApply, presetRecommendation, type GitStatusEntry, type PresetApplyResult, type PresetRecommendation } from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";
import { presetDescriptionLabel } from "./new_project";

export const DEFAULT_COMMIT_MESSAGE = "docs: add design and phases";

export function buildCommitRows(entries: readonly GitStatusEntry[]): [string, string][] {
  return entries.map(({ status, path, orig_path }) =>
    [status, orig_path === null ? path : `${orig_path} → ${path}`],
  );
}

export function validCommitMessage(message: string): boolean {
  return message.trim().length > 0 && !message.includes("\0") && [...message].length <= 2_000;
}

/** プリセットを切り替えたあとに出す文（011 §3.2）。 */
export function presetSwitchNotices(result: PresetApplyResult): string[] {
  const notices = ["プリセットを切り替えました。変わったファイルを確かめて、もう一度「コミット」を押してください"];
  if (result.report.skipped.length > 0) {
    notices.push(`直してあったので書き換えなかったファイル: ${result.report.skipped.join("、")}`);
  }
  if (!result.report.synced) {
    notices.push("設定は切り替えましたが、sync が止まりました。reifu の画面で同期を確かめてください");
  }
  return notices;
}

export interface CommitDialogHooks {
  /** プリセットを切り替えたとき（種類の表示を取り直す）。 */
  onPresetChanged?: () => void;
  /** 切り替えたプリセットに要るツールがないときの「セットアップを開く」。 */
  onOpenSetup?: () => void;
}

export function showCommitDialog(project: string, onCommitted: () => void, hooks: CommitDialogHooks = {}): void {
  const dialog = openDialog("設計をコミット");
  const content = document.createElement("section");
  const footer = document.createElement("footer");
  const close = dialogButton("閉じる", () => dialog.close());
  const error = dialogText("pre", "");
  error.setAttribute("role", "alert");
  let pending = false;
  dialog.addEventListener("cancel", (event) => { if (pending) event.preventDefault(); });
  footer.append(close);
  dialog.append(dialogText("h2", "設計をコミット"), content, error, footer);
  void load(null);

  async function load(switched: PresetApplyResult | null): Promise<void> {
    content.replaceChildren(dialogText("p", "変更を取得しています…"));
    footer.replaceChildren(close);
    try {
      const [entries, recommendation] = await Promise.all([
        commitPreview(project),
        // Older reifu or a failed status: commit without the switch.
        presetRecommendation(project).catch((): PresetRecommendation | null => null),
      ]);
      const rows = buildCommitRows(entries);
      if (!dialog.open) return;
      const notices = switched === null ? [] : switchedNotices(switched);
      if (rows.length === 0) {
        content.replaceChildren(...notices, dialogText("p", "コミットするものがありません"));
        return;
      }
      const list = document.createElement("ul");
      for (const [status, path] of rows) {
        const row = document.createElement("li");
        row.append(dialogText("code", status), document.createTextNode(` ${path}`));
        list.append(row);
      }
      const message = document.createElement("textarea");
      message.rows = 3;
      message.value = DEFAULT_COMMIT_MESSAGE;
      const button = dialogButton("コミット", () => void apply(), true);
      message.addEventListener("input", () => { button.disabled = !validCommitMessage(message.value); });
      let switchBox: HTMLInputElement | null = null;
      const presetRows: HTMLElement[] = [];
      if (recommendation !== null) {
        const label = presetDescriptionLabel(recommendation.recommended);
        const current = recommendation.current === null ? "" : `（今は ${recommendation.current}）`;
        const line = dialogText("p", "Phase 0 で決めたプリセット: ");
        line.append(dialogText("strong", label), document.createTextNode(current));
        switchBox = document.createElement("input");
        switchBox.type = "checkbox";
        switchBox.checked = true;
        presetRows.push(line, dialogField(`プリセットを ${recommendation.recommended} に切り替えてからコミットする`, switchBox));
      }
      content.replaceChildren(...notices, ...presetRows, list, dialogField("コミットメッセージ", message));
      footer.append(button);

      async function apply(): Promise<void> {
        pending = true;
        button.disabled = close.disabled = message.disabled = true;
        if (switchBox !== null) switchBox.disabled = true;
        error.textContent = "";
        try {
          if (recommendation !== null && switchBox?.checked === true) {
            const result = await presetApply(project, recommendation.recommended);
            hooks.onPresetChanged?.();
            pending = false;
            close.disabled = false;
            await load(result);
            return;
          }
          await commitApply(project, message.value);
          dialog.close();
          onCommitted();
        } catch (err) {
          error.textContent = formatError(err).text;
        } finally {
          pending = false;
          close.disabled = message.disabled = false;
          if (switchBox !== null) switchBox.disabled = false;
          button.disabled = !validCommitMessage(message.value);
        }
      }
    } catch (err) {
      content.replaceChildren();
      error.textContent = formatError(err).text;
    }
  }

  function switchedNotices(result: PresetApplyResult): HTMLElement[] {
    const notices: HTMLElement[] = presetSwitchNotices(result).map((text) => {
      const notice = dialogText("p", text);
      notice.setAttribute("role", "status");
      return notice;
    });
    if (result.missing_tools.length > 0) {
      const warning = document.createElement("div");
      warning.className = "reifu-warnings-alert setup-preset-warning";
      warning.setAttribute("role", "status");
      const names = result.missing_tools.map((tool) => tool.label).join("・");
      warning.append(
        dialogText("p", `このプリセットのランには ${names} が要ります`),
        dialogButton("セットアップを開く", () => hooks.onOpenSetup?.()),
      );
      notices.push(warning);
    }
    return notices;
  }
}

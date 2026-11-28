import { commitApply, commitPreview, type GitStatusEntry } from "./api";
import { dialogButton, dialogField, dialogText, openDialog } from "./dialog";
import { formatError } from "./toast";

export const DEFAULT_COMMIT_MESSAGE = "docs: add design and phases";

export function buildCommitRows(entries: readonly GitStatusEntry[]): [string, string][] {
  return entries.map(({ status, path, orig_path }) =>
    [status, orig_path === null ? path : `${orig_path} → ${path}`],
  );
}

export function validCommitMessage(message: string): boolean {
  return message.trim().length > 0 && !message.includes("\0") && [...message].length <= 2_000;
}

export function showCommitDialog(project: string, onCommitted: () => void): void {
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
  void load();

  async function load(): Promise<void> {
    content.replaceChildren(dialogText("p", "変更を取得しています…"));
    try {
      const rows = buildCommitRows(await commitPreview(project));
      if (!dialog.open) return;
      if (rows.length === 0) {
        content.replaceChildren(dialogText("p", "コミットするものがありません"));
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
      const commit = dialogButton("コミット", () => void apply(), true);
      message.addEventListener("input", () => { commit.disabled = !validCommitMessage(message.value); });
      content.replaceChildren(list, dialogField("コミットメッセージ", message));
      footer.append(commit);

      async function apply(): Promise<void> {
        pending = true;
        commit.disabled = close.disabled = message.disabled = true;
        error.textContent = "";
        try {
          await commitApply(project, message.value);
          dialog.close();
          onCommitted();
        } catch (err) {
          error.textContent = formatError(err).text;
        } finally {
          pending = false;
          close.disabled = message.disabled = false;
          commit.disabled = !validCommitMessage(message.value);
        }
      }
    } catch (err) {
      content.replaceChildren();
      error.textContent = formatError(err).text;
    }
  }
}
